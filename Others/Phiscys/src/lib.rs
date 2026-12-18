use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use std::collections::VecDeque;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

// ============================================================================
// MÓDULO DE ÁUDIO MULTIPLATAFORMA (Efeitos + Som Ambiente Espacial Contínuo)
// ============================================================================
mod som {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;

    static SONS_ATIVOS: AtomicUsize = AtomicUsize::new(0);

    fn gerar_pcm_16bit(freq_ini: f32, freq_fim: f32, duracao_seg: f32, volume_max: f32) -> Vec<i16> {
        let taxa = 22050;
        let total = (duracao_seg * taxa as f32) as usize;
        let mut buffer = Vec::with_capacity(total);

        for i in 0..total {
            let progresso = i as f32 / total as f32;
            let tempo = i as f32 / taxa as f32;
            let freq = freq_ini + (freq_fim - freq_ini) * progresso;
            let volume = (1.0 - progresso).powi(2) * volume_max;
            let amostra = (tempo * freq * std::f32::consts::TAU).sin() * volume;
            buffer.push((amostra * i16::MAX as f32) as i16);
        }
        buffer
    }

    // --- ANDROID (AudioTrack JNI: MODE_STATIC para efeitos + MODE_STREAM para espaço) ---
    #[cfg(target_os = "android")]
    pub struct MotorAudio {
        ambiente_ativo: Arc<AtomicBool>,
    }

    #[cfg(target_os = "android")]
    impl MotorAudio {
        pub fn novo() -> Self {
            let ativo = Arc::new(AtomicBool::new(true));
            let ativo_clone = ativo.clone();

            std::thread::spawn(move || {
                let _ = loop_ambiente_jni(ativo_clone);
            });

            Self {
                ambiente_ativo: ativo,
            }
        }

        pub fn definir_ativo(&self, ativo: bool) {
            self.ambiente_ativo.store(ativo, Ordering::Relaxed);
        }

        pub fn tocar(&self, freq_ini: f32, freq_fim: f32, duracao_seg: f32, volume: f32) {
            if !self.ambiente_ativo.load(Ordering::Relaxed) {
                return;
            }
            if SONS_ATIVOS.load(Ordering::Relaxed) >= 4 {
                return;
            }
            SONS_ATIVOS.fetch_add(1, Ordering::Relaxed);

            std::thread::spawn(move || {
                let _ = tocar_jni(freq_ini, freq_fim, duracao_seg, volume);
                SONS_ATIVOS.fetch_sub(1, Ordering::Relaxed);
            });
        }
    }

    #[cfg(target_os = "android")]
    fn tocar_jni(freq_ini: f32, freq_fim: f32, duracao_seg: f32, volume: f32) -> jni::errors::Result<()> {
        let ctx = ndk_context::android_context();
        let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }?;
        let mut env = vm.attach_current_thread()?;

        let samples = gerar_pcm_16bit(freq_ini, freq_fim, duracao_seg, volume);
        let num_bytes = (samples.len() * 2) as i32;

        let audio_track = env.new_object(
            "android/media/AudioTrack",
            "(IIIIII)V",
            &[
                3.into(),
                22050.into(),
                4.into(),
                2.into(),
                num_bytes.into(),
                0.into(),
            ],
        )?;

        let j_array = env.new_short_array(samples.len() as i32)?;
        env.set_short_array_region(&j_array, 0, &samples)?;

        env.call_method(
            &audio_track,
            "write",
            "([SII)I",
            &[(&j_array).into(), 0.into(), (samples.len() as i32).into()],
        )?;
        env.call_method(&audio_track, "play", "()V", &[])?;

        std::thread::sleep(std::time::Duration::from_secs_f32(duracao_seg + 0.05));
        env.call_method(&audio_track, "stop", "()V", &[])?;
        env.call_method(&audio_track, "release", "()V", &[])?;

        Ok(())
    }

    #[cfg(target_os = "android")]
    fn loop_ambiente_jni(ativo: Arc<AtomicBool>) -> jni::errors::Result<()> {
        let ctx = ndk_context::android_context();
        let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }?;
        let mut env = vm.attach_current_thread()?;

        let taxa = 11025;
        let chunk_len = 4096;
        let num_bytes = (chunk_len * 2) as i32;

        let audio_track = env.new_object(
            "android/media/AudioTrack",
            "(IIIIII)V",
            &[
                3.into(),
                taxa.into(),
                4.into(),
                2.into(),
                (num_bytes * 2).into(),
                1.into(),
            ],
        )?;

        env.call_method(&audio_track, "play", "()V", &[])?;
        let j_array = env.new_short_array(chunk_len as i32)?;
        let mut buffer = vec![0i16; chunk_len];
        let mut fase = 0.0_f32;

        loop {
            let ligado = ativo.load(Ordering::Relaxed);
            for sample in buffer.iter_mut() {
                if ligado {
                    let onda1 = (fase * 55.0 * std::f32::consts::TAU).sin();
                    let onda2 = (fase * 82.5 * std::f32::consts::TAU).sin() * 0.4;
                    let lfo = 0.7 + 0.3 * (fase * 0.25 * std::f32::consts::TAU).sin();
                    let val = (onda1 + onda2) * 0.035 * lfo;
                    *sample = (val * i16::MAX as f32) as i16;
                } else {
                    *sample = 0;
                }
                fase += 1.0 / taxa as f32;
                if fase > 1000.0 {
                    fase -= 1000.0;
                }
            }

            env.set_short_array_region(&j_array, 0, &buffer)?;
            env.call_method(
                &audio_track,
                "write",
                "([SII)I",
                &[(&j_array).into(), 0.into(), (chunk_len as i32).into()],
            )?;
        }
    }

    // --- WINDOWS / DESKTOP (Rodio) ---
    #[cfg(not(target_os = "android"))]
    struct DroneEspacial {
        fase: f32,
        ativo: Arc<AtomicBool>,
    }

    #[cfg(not(target_os = "android"))]
    impl Iterator for DroneEspacial {
        type Item = f32;
        fn next(&mut self) -> Option<Self::Item> {
            let ligado = self.ativo.load(Ordering::Relaxed);
            let val = if ligado {
                let onda1 = (self.fase * 55.0 * std::f32::consts::TAU).sin();
                let onda2 = (self.fase * 82.5 * std::f32::consts::TAU).sin() * 0.4;
                let lfo = 0.7 + 0.3 * (self.fase * 0.25 * std::f32::consts::TAU).sin();
                (onda1 + onda2) * 0.035 * lfo
            } else {
                0.0
            };
            self.fase += 1.0 / 22050.0;
            if self.fase > 1000.0 {
                self.fase -= 1000.0;
            }
            Some(val)
        }
    }

    #[cfg(not(target_os = "android"))]
    impl rodio::Source for DroneEspacial {
        fn current_frame_len(&self) -> Option<usize> {
            None
        }
        fn channels(&self) -> u16 {
            1
        }
        fn sample_rate(&self) -> u32 {
            22050
        }
        fn total_duration(&self) -> Option<std::time::Duration> {
            None
        }
    }

    #[cfg(not(target_os = "android"))]
    pub struct MotorAudio {
        _stream: Option<rodio::OutputStream>,
        handle: Option<rodio::OutputStreamHandle>,
        _ambiente_sink: Option<rodio::Sink>,
        ambiente_ativo: Arc<AtomicBool>,
    }

    #[cfg(not(target_os = "android"))]
    impl MotorAudio {
        pub fn novo() -> Self {
            let ativo = Arc::new(AtomicBool::new(true));
            match rodio::OutputStream::try_default() {
                Ok((s, h)) => {
                    let amb_sink = rodio::Sink::try_new(&h).ok();
                    if let Some(ref sink) = amb_sink {
                        sink.append(DroneEspacial {
                            fase: 0.0,
                            ativo: ativo.clone(),
                        });
                    }
                    Self {
                        _stream: Some(s),
                        handle: Some(h),
                        _ambiente_sink: amb_sink,
                        ambiente_ativo: ativo,
                    }
                }
                Err(_) => Self {
                    _stream: None,
                    handle: None,
                    _ambiente_sink: None,
                    ambiente_ativo: ativo,
                },
            }
        }

        pub fn definir_ativo(&self, ativo: bool) {
            self.ambiente_ativo.store(ativo, Ordering::Relaxed);
        }

        pub fn tocar(&self, freq_ini: f32, freq_fim: f32, duracao_seg: f32, volume: f32) {
            if !self.ambiente_ativo.load(Ordering::Relaxed) {
                return;
            }
            if SONS_ATIVOS.load(Ordering::Relaxed) >= 4 {
                return;
            }
            if let Some(h) = &self.handle {
                if let Ok(sink) = rodio::Sink::try_new(h) {
                    let samples = gerar_pcm_16bit(freq_ini, freq_fim, duracao_seg, volume);
                    let source = rodio::buffer::SamplesBuffer::new(1, 22050, samples);
                    SONS_ATIVOS.fetch_add(1, Ordering::Relaxed);
                    sink.append(source);
                    std::thread::spawn(move || {
                        sink.sleep_until_end();
                        SONS_ATIVOS.fetch_sub(1, Ordering::Relaxed);
                    });
                }
            }
        }
    }
}

// ============================================================================
// REDE LAN UDP: HOST AUTORITATIVO, COMANDOS DOS CLIENTES, PING E JOGADORES
// ============================================================================
mod lan {
    use super::{Instant, Particula, Pos2, Vec2, MAX_PARTICULAS};
    use std::collections::{HashMap, VecDeque};
    use std::net::{SocketAddr, UdpSocket};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    pub const PORTA_LAN: u16 = 47821;
    const MAX_CLIENTES: usize = 8;
    const INTERVALO_SNAPSHOT: Duration = Duration::from_millis(85);
    const INTERVALO_POSICAO: Duration = Duration::from_millis(90);
    const INTERVALO_PING: Duration = Duration::from_secs(1);
    const TEMPO_EXPIRAR_JOGADOR: Duration = Duration::from_secs(12);

    #[derive(Clone, Copy, PartialEq)]
    pub enum PapelLan {
        Desconectado,
        Host,
        Cliente,
    }

    #[derive(Clone)]
    pub struct ServidorLan {
        pub addr: SocketAddr,
        pub nome: String,
        pub corpos: u32,
        pub ultimo_visto: Instant,
    }

    #[derive(Clone, Copy)]
    pub struct JogadorLan {
        pub id: u32,
        pub cor: [u8; 3],
        pub pos: Pos2,
        pub ativo: bool,
        pub host: bool,
        pub ping_ms: Option<u32>,
    }

    #[derive(Clone, Copy)]
    pub enum AcaoRemota {
        Orbita { quantidade: u32 },
        Reset,
        CriarParticula { pos: Pos2, vel: Vec2, massa: f32 },
        CriarMateria { pos: Pos2 },
    }

    #[derive(Clone)]
    struct Peer {
        id: u32,
        cor: [u8; 3],
        x: f32,
        y: f32,
        ativo: bool,
        ping_ms: Option<u32>,
        ping_at: Option<Instant>,
        ultimo_visto: Instant,
    }

    #[derive(Clone, Copy)]
    struct ParticulaRemota {
        x: f32,
        y: f32,
        vx: f32,
        vy: f32,
        massa: f32,
        angulo_jato: f32,
        materia_consumida: f32,
    }

    struct SnapshotRemoto {
        particulas: Vec<ParticulaRemota>,
        jogadores: Vec<JogadorLan>,
    }

    pub struct RedeLan {
        pub papel: PapelLan,
        socket: Option<UdpSocket>,
        pub servidores: Arc<Mutex<Vec<ServidorLan>>>,
        host_conectado: Option<SocketAddr>,
        snapshot_remoto: Arc<Mutex<Option<SnapshotRemoto>>>,
        peers: Arc<Mutex<HashMap<SocketAddr, Peer>>>,
        acoes_recebidas: Arc<Mutex<VecDeque<AcaoRemota>>>,
        identidade_local: Arc<Mutex<(u32, [u8; 3])>>,
        host_esperado: Arc<Mutex<Option<SocketAddr>>>,
        ping_pendente: Arc<Mutex<HashMap<u32, (Instant, SocketAddr)>>>,
        ping_cliente: Arc<Mutex<Option<(u32, Instant)>>>,
        pub status: String,
        pub ultimo_erro_udp: Arc<Mutex<Option<String>>>,
        pub ip_host_manual: String,
        rodando: Arc<AtomicBool>,
        jogadores_cache: Vec<JogadorLan>,
        cursor_local: Pos2,
        cursor_ativo: bool,
        cor_local: [u8; 3],
        ultimo_snapshot: Instant,
        ultimo_beacon: Instant,
        ultimo_ping: Instant,
        ultima_posicao: Instant,
        ultimo_join: Instant,
        sequencia_ping: u32,
    }

    impl Default for RedeLan {
        fn default() -> Self {
            let agora = Instant::now();
            let seed = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos() as u64;
            let cor = cor_aleatoria(seed ^ 0xA53C_91D7);
            Self {
                papel: PapelLan::Desconectado,
                socket: None,
                servidores: Arc::new(Mutex::new(Vec::new())),
                host_conectado: None,
                snapshot_remoto: Arc::new(Mutex::new(None)),
                peers: Arc::new(Mutex::new(HashMap::new())),
                acoes_recebidas: Arc::new(Mutex::new(VecDeque::new())),
                identidade_local: Arc::new(Mutex::new((0, cor))),
                host_esperado: Arc::new(Mutex::new(None)),
                ping_pendente: Arc::new(Mutex::new(HashMap::new())),
                ping_cliente: Arc::new(Mutex::new(None)),
                status: "Offline".to_string(),
                ultimo_erro_udp: Arc::new(Mutex::new(None)),
                ip_host_manual: String::new(),
                rodando: Arc::new(AtomicBool::new(false)),
                jogadores_cache: Vec::new(),
                cursor_local: Pos2::ZERO,
                cursor_ativo: false,
                cor_local: cor,
                ultimo_snapshot: agora - Duration::from_secs(2),
                ultimo_beacon: agora - Duration::from_secs(2),
                ultimo_ping: agora - Duration::from_secs(2),
                ultima_posicao: agora - Duration::from_secs(2),
                ultimo_join: agora - Duration::from_secs(2),
                sequencia_ping: 1,
            }
        }
    }

    impl RedeLan {
        fn registrar_erro(&self, mensagem: String) {
            if let Ok(mut erro) = self.ultimo_erro_udp.lock() {
                *erro = Some(mensagem);
            }
        }

        fn abrir_socket(&mut self, endereco: &str) -> Result<(), String> {
            let socket = UdpSocket::bind(endereco).map_err(|e| e.to_string())?;
            socket.set_nonblocking(true).map_err(|e| e.to_string())?;
            if let Err(e) = socket.set_broadcast(true) {
                self.registrar_erro(format!("Broadcast indisponível; conexão por IP ainda pode funcionar: {e}"));
            }
            self.socket = Some(socket);
            Ok(())
        }

        pub fn iniciar_host(&mut self) {
            self.parar();
            match self.abrir_socket(&format!("0.0.0.0:{PORTA_LAN}")) {
                Ok(()) => {
                    self.papel = PapelLan::Host;
                    self.host_conectado = None;
                    self.cursor_ativo = false;
                    self.status = format!("Host ativo na porta {PORTA_LAN}");
                    self.spawn_listener();
                }
                Err(e) => self.status = format!("Erro ao abrir host: {e}"),
            }
        }

        pub fn iniciar_busca_servidores(&mut self) {
            if self.papel == PapelLan::Host {
                self.status = "Desconecte o host antes de procurar outro servidor".to_string();
                return;
            }

            if self.socket.is_none() {
                if let Err(e) = self.abrir_socket("0.0.0.0:0") {
                    self.status = format!("Erro ao abrir socket UDP: {e}");
                    return;
                }
                self.papel = PapelLan::Cliente;
                self.spawn_listener();
            } else if self.papel == PapelLan::Desconectado {
                self.papel = PapelLan::Cliente;
            }

            self.status = "Procurando servidores LAN...".to_string();
            self.enviar_descoberta();
        }

        pub fn conectar_servidor(&mut self, addr: SocketAddr) {
            if self.papel == PapelLan::Host {
                self.status = "Desconecte o host antes de conectar como cliente".to_string();
                return;
            }
            if self.socket.is_none() {
                self.iniciar_busca_servidores();
            }
            if self.socket.is_none() {
                return;
            }

            self.host_conectado = Some(addr);
            if let Ok(mut esperado) = self.host_esperado.lock() {
                *esperado = Some(addr);
            }
            self.papel = PapelLan::Cliente;
            self.ultimo_join = Instant::now() - Duration::from_secs(2);
            self.status = format!("Conectando a {addr}...");
            self.enviar_join();
        }

        pub fn conectar_ip_manual(&mut self) {
            let ip = self.ip_host_manual.trim().to_string();
            if ip.is_empty() {
                self.status = "Informe o IP do host".to_string();
                return;
            }
            match format!("{ip}:{PORTA_LAN}").parse::<SocketAddr>() {
                Ok(addr) => {
                    if self.socket.is_none() {
                        self.iniciar_busca_servidores();
                    }
                    self.conectar_servidor(addr);
                }
                Err(_) => self.status = "IP inválido".to_string(),
            }
        }

        fn enviar_descoberta(&self) {
            let Some(sock) = self.socket.as_ref() else { return; };
            let broadcast = SocketAddr::from(([255, 255, 255, 255], PORTA_LAN));
            if let Err(e) = sock.send_to(b"DISCOVER_COSMOS", broadcast) {
                self.registrar_erro(format!("Descoberta por broadcast falhou: {e}. Tente conectar pelo IP."));
            }
        }

        fn enviar_join(&self) {
            if let (Some(sock), Some(host)) = (self.socket.as_ref(), self.host_conectado) {
                if let Err(e) = sock.send_to(b"JOIN_COSMOS", host) {
                    self.registrar_erro(format!("Falha ao solicitar entrada no host: {e}"));
                }
            }
        }

        pub fn atualizar_cursor(&mut self, pos: Pos2, ativo: bool) {
            self.cursor_local = pos;
            self.cursor_ativo = ativo;
        }

        pub fn enviar_acao(&self, acao: AcaoRemota) {
            if self.papel != PapelLan::Cliente {
                return;
            }
            let (Some(sock), Some(host)) = (self.socket.as_ref(), self.host_conectado) else { return; };
            let mut pacote = Vec::with_capacity(32);
            pacote.extend_from_slice(b"ACTN");
            match acao {
                AcaoRemota::Orbita { quantidade } => {
                    pacote.push(3);
                    pacote.extend_from_slice(&quantidade.to_le_bytes());
                }
                AcaoRemota::Reset => pacote.push(4),
                AcaoRemota::CriarParticula { pos, vel, massa } => {
                    pacote.push(1);
                    for valor in [pos.x, pos.y, vel.x, vel.y, massa] {
                        pacote.extend_from_slice(&valor.to_le_bytes());
                    }
                }
                AcaoRemota::CriarMateria { pos } => {
                    pacote.push(2);
                    pacote.extend_from_slice(&pos.x.to_le_bytes());
                    pacote.extend_from_slice(&pos.y.to_le_bytes());
                }
            }
            if let Err(e) = sock.send_to(&pacote, host) {
                self.registrar_erro(format!("Falha ao enviar ação para o host: {e}"));
            }
        }

        pub fn parar(&mut self) {
            if self.papel == PapelLan::Cliente {
                if let (Some(sock), Some(host)) = (self.socket.as_ref(), self.host_conectado) {
                    let _ = sock.send_to(b"LEAVE_COSMOS", host);
                }
            }
            self.rodando.store(false, Ordering::Relaxed);
            self.papel = PapelLan::Desconectado;
            self.host_conectado = None;
            self.socket = None;
            self.jogadores_cache.clear();
            self.cursor_ativo = false;
            self.status = "Offline".to_string();

            if let Ok(mut esperado) = self.host_esperado.lock() { *esperado = None; }
            if let Ok(mut snapshot) = self.snapshot_remoto.lock() { *snapshot = None; }
            if let Ok(mut peers) = self.peers.lock() { peers.clear(); }
            if let Ok(mut acoes) = self.acoes_recebidas.lock() { acoes.clear(); }
            if let Ok(mut ping) = self.ping_cliente.lock() { *ping = None; }
            if let Ok(mut pendentes) = self.ping_pendente.lock() { pendentes.clear(); }
            if let Ok(mut servidores) = self.servidores.lock() { servidores.clear(); }
        }

        fn spawn_listener(&mut self) {
            let Some(sock) = self.socket.as_ref().and_then(|s| s.try_clone().ok()) else { return; };
            let rodando = Arc::new(AtomicBool::new(true));
            self.rodando = rodando.clone();

            let is_host = self.papel == PapelLan::Host;
            let servidores = self.servidores.clone();
            let peers = self.peers.clone();
            let acoes = self.acoes_recebidas.clone();
            let snapshot_remoto = self.snapshot_remoto.clone();
            let identidade = self.identidade_local.clone();
            let host_esperado = self.host_esperado.clone();
            let ping_pendente = self.ping_pendente.clone();
            let ping_cliente = self.ping_cliente.clone();
            let erro_udp = self.ultimo_erro_udp.clone();

            std::thread::spawn(move || {
                let mut buffer = [0u8; 8192];
                while rodando.load(Ordering::Relaxed) {
                    match sock.recv_from(&mut buffer) {
                        Ok((n, origem)) => {
                            let dados = &buffer[..n];
                            if dados == b"DISCOVER_COSMOS" && is_host {
                                let _ = sock.send_to(b"HOST_COSMOS", origem);
                            } else if dados == b"HOST_COSMOS" && !is_host {
                                registrar_servidor(&servidores, origem, 0);
                            } else if dados == b"JOIN_COSMOS" && is_host {
                                if let Some((id, cor)) = obter_ou_criar_peer(&peers, origem) {
                                    let mut resposta = Vec::with_capacity(11);
                                    resposta.extend_from_slice(b"WELC");
                                    resposta.extend_from_slice(&id.to_le_bytes());
                                    resposta.extend_from_slice(&cor);
                                    let _ = sock.send_to(&resposta, origem);
                                }
                            } else if dados == b"LEAVE_COSMOS" && is_host {
                                if let Ok(mut lista) = peers.lock() { lista.remove(&origem); }
                            } else if dados.len() >= 8 && &dados[0..4] == b"PING" {
                                let mut resposta = Vec::with_capacity(8);
                                resposta.extend_from_slice(b"PONG");
                                resposta.extend_from_slice(&dados[4..8]);
                                let _ = sock.send_to(&resposta, origem);
                                if is_host {
                                    if let Ok(mut lista) = peers.lock() {
                                        if let Some(peer) = lista.get_mut(&origem) {
                                            peer.ultimo_visto = Instant::now();
                                        }
                                    }
                                }
                            } else if dados.len() >= 8 && &dados[0..4] == b"PONG" {
                                let seq = u32::from_le_bytes([dados[4], dados[5], dados[6], dados[7]]);
                                let pendente = ping_pendente.lock().ok().and_then(|mut p| {
                                    if p.get(&seq).map(|(_, destino)| *destino == origem).unwrap_or(false) {
                                        p.remove(&seq)
                                    } else { None }
                                });
                                if let Some((inicio, destino)) = pendente {
                                    if destino == origem {
                                        let ms = Instant::now().duration_since(inicio).as_millis().min(u32::MAX as u128) as u32;
                                        if is_host {
                                            if let Ok(mut lista) = peers.lock() {
                                                if let Some(peer) = lista.get_mut(&origem) {
                                                    peer.ping_ms = Some(ms);
                                                    peer.ping_at = Some(Instant::now());
                                                    peer.ultimo_visto = Instant::now();
                                                }
                                            }
                                        } else if let Ok(mut ping) = ping_cliente.lock() {
                                            *ping = Some((ms, Instant::now()));
                                        }
                                    }
                                }
                            } else if dados.starts_with(b"WELC") && !is_host && n >= 11 {
                                let id = u32::from_le_bytes([dados[4], dados[5], dados[6], dados[7]]);
                                let cor = [dados[8], dados[9], dados[10]];
                                if let Ok(mut ident) = identidade.lock() { *ident = (id, cor); }
                                registrar_servidor(&servidores, origem, 0);
                            } else if dados.starts_with(b"POSI") && is_host && n >= 17 {
                                let id = u32::from_le_bytes([dados[4], dados[5], dados[6], dados[7]]);
                                if let (Some(x), Some(y)) = (ler_f32(dados, 8), ler_f32(dados, 12)) {
                                    if let Ok(mut lista) = peers.lock() {
                                        if let Some(peer) = lista.get_mut(&origem) {
                                            if peer.id == id {
                                                peer.x = x;
                                                peer.y = y;
                                                peer.ativo = dados[16] != 0;
                                                peer.ultimo_visto = Instant::now();
                                            }
                                        }
                                    }
                                }
                            } else if dados.starts_with(b"ACTN") && is_host {
                                let autorizado = peers.lock().map(|p| p.contains_key(&origem)).unwrap_or(false);
                                if autorizado {
                                    if let Some(acao) = decodificar_acao(dados) {
                                        if let Ok(mut fila) = acoes.lock() {
                                            if fila.len() < 64 { fila.push_back(acao); }
                                        }
                                    }
                                }
                            } else if dados.starts_with(b"SNAP") && !is_host {
                                let esperado = host_esperado.lock().ok().and_then(|h| *h);
                                if esperado.map(|addr| addr == origem).unwrap_or(false) {
                                    if let Some(snapshot) = decodificar_snapshot(dados) {
                                        registrar_servidor(&servidores, origem, snapshot.particulas.len() as u32);
                                        if let Ok(mut destino) = snapshot_remoto.lock() { *destino = Some(snapshot); }
                                    }
                                }
                            }
                        }
                        Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(4));
                        }
                        Err(e) => {
                            if rodando.load(Ordering::Relaxed) {
                                if let Ok(mut erro) = erro_udp.lock() { *erro = Some(format!("Listener UDP: {e}")); }
                            }
                            break;
                        }
                    }
                }
            });
        }

        fn enviar_ping(&mut self, destino: SocketAddr) {
            let Some(sock) = self.socket.as_ref() else { return; };
            self.sequencia_ping = self.sequencia_ping.wrapping_add(1).max(1);
            let seq = self.sequencia_ping;
            let mut pacote = Vec::with_capacity(8);
            pacote.extend_from_slice(b"PING");
            pacote.extend_from_slice(&seq.to_le_bytes());
            if let Ok(mut pendentes) = self.ping_pendente.lock() {
                pendentes.insert(seq, (Instant::now(), destino));
                if pendentes.len() > 64 {
                    pendentes.retain(|_, (inicio, _)| inicio.elapsed() < Duration::from_secs(5));
                }
            }
            let _ = sock.send_to(&pacote, destino);
        }

        pub fn tick_sync(&mut self, particulas: &mut Vec<Particula>) -> Vec<AcaoRemota> {
            let agora = Instant::now();
            if let Ok(mut servidores) = self.servidores.lock() {
                servidores.retain(|s| agora.duration_since(s.ultimo_visto) < Duration::from_secs(12));
            }

            match self.papel {
                PapelLan::Desconectado => {}
                PapelLan::Host => {
                    if agora.duration_since(self.ultimo_beacon) >= Duration::from_secs(3) {
                        self.ultimo_beacon = agora;
                        if let Some(sock) = self.socket.as_ref() {
                            let broadcast = SocketAddr::from(([255, 255, 255, 255], PORTA_LAN));
                            let _ = sock.send_to(b"HOST_COSMOS", broadcast);
                        }
                    }

                    let mut lista_peers: Vec<(SocketAddr, Peer)> = Vec::new();
                    if let Ok(mut peers) = self.peers.lock() {
                        peers.retain(|_, p| agora.duration_since(p.ultimo_visto) < TEMPO_EXPIRAR_JOGADOR);
                        lista_peers.extend(peers.iter().map(|(addr, peer)| (*addr, peer.clone())));
                    }

                    self.jogadores_cache.clear();
                    self.jogadores_cache.push(JogadorLan {
                        id: 0,
                        cor: self.cor_local,
                        pos: self.cursor_local,
                        ativo: self.cursor_ativo,
                        host: true,
                        ping_ms: None,
                    });
                    for (_, peer) in &lista_peers {
                        self.jogadores_cache.push(JogadorLan {
                            id: peer.id,
                            cor: peer.cor,
                            pos: Pos2::new(peer.x, peer.y),
                            ativo: peer.ativo && agora.duration_since(peer.ultimo_visto) < Duration::from_secs(3),
                            host: false,
                            ping_ms: match (peer.ping_ms, peer.ping_at) {
                                (Some(ms), Some(medido_em)) if medido_em.elapsed() < Duration::from_secs(3) => Some(ms),
                                (Some(_), Some(_)) => Some(u32::MAX),
                                _ => None,
                            },
                        });
                    }

                    if agora.duration_since(self.ultimo_ping) >= INTERVALO_PING {
                        self.ultimo_ping = agora;
                        for (addr, _) in &lista_peers { self.enviar_ping(*addr); }
                    }

                    if agora.duration_since(self.ultimo_snapshot) >= INTERVALO_SNAPSHOT {
                        self.ultimo_snapshot = agora;
                        if let Some(sock) = self.socket.as_ref() {
                            let pacote = codificar_snapshot(particulas, &self.jogadores_cache);
                            for (addr, _) in &lista_peers { let _ = sock.send_to(&pacote, *addr); }
                        }
                    }
                }
                PapelLan::Cliente => {
                    if let Some(host) = self.host_conectado {
                        if agora.duration_since(self.ultimo_join) >= Duration::from_secs(2) {
                            self.ultimo_join = agora;
                            self.enviar_join();
                        }
                        if agora.duration_since(self.ultima_posicao) >= INTERVALO_POSICAO {
                            self.ultima_posicao = agora;
                            if let Some(sock) = self.socket.as_ref() {
                                let id = self.identidade_local.lock().map(|i| i.0).unwrap_or(0);
                                let mut pacote = Vec::with_capacity(17);
                                pacote.extend_from_slice(b"POSI");
                                pacote.extend_from_slice(&id.to_le_bytes());
                                pacote.extend_from_slice(&self.cursor_local.x.to_le_bytes());
                                pacote.extend_from_slice(&self.cursor_local.y.to_le_bytes());
                                pacote.push(u8::from(self.cursor_ativo));
                                let _ = sock.send_to(&pacote, host);
                            }
                        }
                        if agora.duration_since(self.ultimo_ping) >= INTERVALO_PING {
                            self.ultimo_ping = agora;
                            self.enviar_ping(host);
                        }
                    } else if agora.duration_since(self.ultimo_beacon) >= Duration::from_secs(2) {
                        self.ultimo_beacon = agora;
                        self.enviar_descoberta();
                    }

                    let snapshot = self.snapshot_remoto.lock().ok().and_then(|mut s| s.take());
                    if let Some(snapshot) = snapshot {
                        let mut novas = Vec::with_capacity(snapshot.particulas.len());
                        let mut anteriores_usadas = vec![false; particulas.len()];
                        let intervalo_snapshot = INTERVALO_SNAPSHOT.as_secs_f32();

                        for dados in snapshot.particulas {
                            let mut p = Particula::nova(
                                Pos2::new(dados.x, dados.y),
                                Vec2::new(dados.vx, dados.vy),
                                dados.massa,
                            );
                            p.angulo_jato = dados.angulo_jato;
                            p.materia_consumida_bn = dados.materia_consumida;

                            // Associa a partícula nova à antiga mais próxima ainda não usada.
                            // O índice do vetor não é uma identidade: após fusões/colisões,
                            // ele muda e criava rastros ligando objetos diferentes no cliente.
                            let correspondencia = particulas
                                .iter()
                                .enumerate()
                                .filter(|(indice, _)| !anteriores_usadas[*indice])
                                .map(|(indice, antiga)| (indice, antiga.pos.distance(p.pos)))
                                .min_by(|a, b| a.1.total_cmp(&b.1));

                            if let Some((indice, distancia)) = correspondencia {
                                let antiga = &particulas[indice];
                                let deslocamento_maximo = (
                                    (antiga.vel.length() + p.vel.length())
                                        * intervalo_snapshot
                                        * 1.5
                                        + 20.0
                                )
                                .clamp(24.0, 180.0);

                                if distancia <= deslocamento_maximo {
                                    anteriores_usadas[indice] = true;
                                    p.rastro = antiga.rastro.clone();
                                    if antiga.pos.distance(p.pos) > 0.15 {
                                        if p.rastro.len() >= super::TAMANHO_RASTRO {
                                            p.rastro.pop_front();
                                        }
                                        p.rastro.push_back(p.pos);
                                    }
                                } else {
                                    p.rastro.push_back(p.pos);
                                }
                            } else {
                                p.rastro.push_back(p.pos);
                            }

                            novas.push(p);
                        }

                        *particulas = novas;
                        self.jogadores_cache = snapshot.jogadores;
                        self.status = format!("Conectado: {} corpos / {} jogadores", particulas.len(), self.jogadores_cache.len());
                    }
                }
            }

            if self.papel == PapelLan::Host {
                let mut acoes = Vec::new();
                if let Ok(mut fila) = self.acoes_recebidas.lock() {
                    while let Some(acao) = fila.pop_front() { acoes.push(acao); }
                }
                acoes
            } else {
                Vec::new()
            }
        }

        pub fn esta_online(&self) -> bool {
            self.papel != PapelLan::Desconectado
        }

        pub fn jogadores(&self) -> &[JogadorLan] {
            &self.jogadores_cache
        }

        pub fn cor_jogador_local(&self) -> [u8; 3] {
            self.identidade_local.lock().map(|i| i.1).unwrap_or(self.cor_local)
        }

        pub fn id_jogador_local(&self) -> u32 {
            self.identidade_local.lock().map(|i| i.0).unwrap_or(0)
        }

        pub fn ping_ms(&self) -> Option<u32> {
            match self.papel {
                PapelLan::Desconectado => None,
                PapelLan::Cliente => self.ping_cliente.lock().ok().and_then(|p| {
                    p.as_ref().map(|(ms, medido_em)| {
                        if medido_em.elapsed() < Duration::from_secs(3) { *ms } else { u32::MAX }
                    })
                }),
                PapelLan::Host => {
                    let total_jogadores = self.jogadores_cache.iter().filter(|j| !j.host).count();
                    if total_jogadores == 0 { return None; }
                    let (soma, quantidade, falha) = self.jogadores_cache.iter()
                        .filter(|j| !j.host)
                        .fold((0u64, 0usize, false), |(soma, n, falha), j| match j.ping_ms {
                            Some(ms) if ms == u32::MAX => (soma, n, true),
                            Some(ms) => (soma + ms as u64, n + 1, falha),
                            None => (soma, n, true),
                        });
                    if falha || quantidade != total_jogadores { Some(u32::MAX) }
                    else { Some((soma / quantidade as u64) as u32) }
                }
            }
        }
    }

    fn cor_aleatoria(seed: u64) -> [u8; 3] {
        let mut x = seed ^ 0x9E37_79B9_7F4A_7C15;
        let mut proximo = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        [
            75 + (proximo() % 170) as u8,
            75 + (proximo() % 170) as u8,
            75 + (proximo() % 170) as u8,
        ]
    }

    fn obter_ou_criar_peer(
        peers: &Arc<Mutex<HashMap<SocketAddr, Peer>>>,
        addr: SocketAddr,
    ) -> Option<(u32, [u8; 3])> {
        let mut lista = peers.lock().ok()?;
        if let Some(peer) = lista.get_mut(&addr) {
            peer.ultimo_visto = Instant::now();
            return Some((peer.id, peer.cor));
        }
        if lista.len() >= MAX_CLIENTES { return None; }
        let id = lista.values().map(|p| p.id).max().unwrap_or(0).saturating_add(1);
        let tempo = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos() as u64;
        let seed = tempo ^ ((addr.port() as u64) << 32) ^ id as u64;
        let cor = cor_aleatoria(seed);
        lista.insert(addr, Peer {
            id,
            cor,
            x: 0.0,
            y: 0.0,
            ativo: false,
            ping_ms: None,
            ping_at: None,
            ultimo_visto: Instant::now(),
        });
        Some((id, cor))
    }

    fn ler_f32(dados: &[u8], inicio: usize) -> Option<f32> {
        let fatia = dados.get(inicio..inicio.checked_add(4)?)?;
        let valor = f32::from_le_bytes([fatia[0], fatia[1], fatia[2], fatia[3]]);
        if valor.is_finite() { Some(valor) } else { None }
    }

    fn decodificar_acao(dados: &[u8]) -> Option<AcaoRemota> {
        if dados.len() < 5 { return None; }
        match dados[4] {
            1 if dados.len() >= 25 => Some(AcaoRemota::CriarParticula {
                pos: Pos2::new(ler_f32(dados, 5)?, ler_f32(dados, 9)?),
                vel: Vec2::new(ler_f32(dados, 13)?, ler_f32(dados, 17)?),
                massa: ler_f32(dados, 21)?.clamp(0.1, 2400.0),
            }),
            2 if dados.len() >= 13 => Some(AcaoRemota::CriarMateria {
                pos: Pos2::new(ler_f32(dados, 5)?, ler_f32(dados, 9)?),
            }),
            3 if dados.len() >= 9 => {
                let n = u32::from_le_bytes([dados[5], dados[6], dados[7], dados[8]]).clamp(1, 40);
                Some(AcaoRemota::Orbita { quantidade: n })
            }
            4 => Some(AcaoRemota::Reset),
            _ => None,
        }
    }

    fn codificar_snapshot(particulas: &[Particula], jogadores: &[JogadorLan]) -> Vec<u8> {
        let quantidade = particulas.len().min(MAX_PARTICULAS).min(u16::MAX as usize);
        let n_jogadores = jogadores.len().min((MAX_CLIENTES + 1).min(u8::MAX as usize));
        let mut pacote = Vec::with_capacity(8 + quantidade * 28 + n_jogadores * 16);
        pacote.extend_from_slice(b"SNAP");
        pacote.extend_from_slice(&(quantidade as u16).to_le_bytes());
        pacote.push(n_jogadores as u8);
        pacote.push(0);

        for p in particulas.iter().take(quantidade) {
            for valor in [p.pos.x, p.pos.y, p.vel.x, p.vel.y, p.massa, p.angulo_jato, p.materia_consumida_bn] {
                pacote.extend_from_slice(&valor.to_le_bytes());
            }
        }
        for jogador in jogadores.iter().take(n_jogadores) {
            pacote.extend_from_slice(&jogador.id.to_le_bytes());
            pacote.extend_from_slice(&jogador.cor);
            pacote.push(u8::from(jogador.ativo));
            pacote.extend_from_slice(&jogador.pos.x.to_le_bytes());
            pacote.extend_from_slice(&jogador.pos.y.to_le_bytes());
        }
        pacote
    }

    fn decodificar_snapshot(dados: &[u8]) -> Option<SnapshotRemoto> {
        if dados.len() < 8 { return None; }
        let quantidade = u16::from_le_bytes([dados[4], dados[5]]) as usize;
        let n_jogadores = dados[6] as usize;
        if quantidade > 240 || n_jogadores > MAX_CLIENTES + 1 { return None; }
        let esperado = 8usize.checked_add(quantidade.checked_mul(28)?)?
            .checked_add(n_jogadores.checked_mul(16)?)?;
        if dados.len() < esperado { return None; }

        let mut offset = 8;
        let mut particulas = Vec::with_capacity(quantidade.min(MAX_PARTICULAS));
        for indice in 0..quantidade {
            let particula = ParticulaRemota {
                x: ler_f32(dados, offset)?,
                y: ler_f32(dados, offset + 4)?,
                vx: ler_f32(dados, offset + 8)?,
                vy: ler_f32(dados, offset + 12)?,
                massa: ler_f32(dados, offset + 16)?.clamp(0.1, 2400.0),
                angulo_jato: ler_f32(dados, offset + 20)?,
                materia_consumida: ler_f32(dados, offset + 24)?.max(0.0),
            };
            if indice < MAX_PARTICULAS { particulas.push(particula); }
            offset += 28;
        }

        let mut jogadores = Vec::with_capacity(n_jogadores);
        for _ in 0..n_jogadores {
            let id = u32::from_le_bytes([dados[offset], dados[offset + 1], dados[offset + 2], dados[offset + 3]]);
            let cor = [dados[offset + 4], dados[offset + 5], dados[offset + 6]];
            let ativo = dados[offset + 7] != 0;
            let x = ler_f32(dados, offset + 8)?;
            let y = ler_f32(dados, offset + 12)?;
            jogadores.push(JogadorLan {
                id,
                cor,
                pos: Pos2::new(x, y),
                ativo,
                host: id == 0,
                ping_ms: None,
            });
            offset += 16;
        }
        Some(SnapshotRemoto { particulas, jogadores })
    }

    fn registrar_servidor(servidores: &Arc<Mutex<Vec<ServidorLan>>>, addr: SocketAddr, corpos: u32) {
        if let Ok(mut lista) = servidores.lock() {
            if let Some(servidor) = lista.iter_mut().find(|s| s.addr == addr) {
                servidor.ultimo_visto = Instant::now();
                if corpos > 0 { servidor.corpos = corpos; }
            } else {
                lista.push(ServidorLan {
                    addr,
                    nome: format!("Host {}", addr.ip()),
                    corpos,
                    ultimo_visto: Instant::now(),
                });
            }
        }
    }
}


// ============================================================================
// ESTRUTURAS DE FÍSICA, EVOLUÇÃO ESTELAR E CÂMERA
// ============================================================================
#[cfg(target_os = "android")]
const MAX_PARTICULAS: usize = 96;
#[cfg(not(target_os = "android"))]
const MAX_PARTICULAS: usize = 200;

#[cfg(target_os = "android")]
const MAX_DESTROCOS: usize = 100;
#[cfg(not(target_os = "android"))]
const MAX_DESTROCOS: usize = 250;

#[cfg(target_os = "android")]
const TAMANHO_RASTRO: usize = 12;
#[cfg(not(target_os = "android"))]
const TAMANHO_RASTRO: usize = 22;

#[cfg(target_os = "android")]
const CHANCE_JATO_PULSAR: f32 = 0.24;
#[cfg(not(target_os = "android"))]
const CHANCE_JATO_PULSAR: f32 = 0.75;
const MASSA_ESTRELA: f32 = 65.0;
const MASSA_ESTRELA_NEUTRONS: f32 = 420.0;
const MASSA_BURACO_NEGRO: f32 = 850.0;
const MASSA_MAXIMA: f32 = 2400.0;

#[derive(PartialEq, Clone, Copy)]
enum Ferramenta {
    Cursor,
    Camera,
    GerarMateria,
}

#[derive(PartialEq, Clone, Copy)]
enum EstagioCorpo {
    Materia,
    Estrela,
    EstrelaDeNeutrons,
    BuracoNegro,
}

impl EstagioCorpo {
    fn rank(self) -> u8 {
        match self {
            Self::Materia => 0,
            Self::Estrela => 1,
            Self::EstrelaDeNeutrons => 2,
            Self::BuracoNegro => 3,
        }
    }

    fn max_estagio(self, outro: Self) -> Self {
        if self.rank() >= outro.rank() { self } else { outro }
    }
}

#[derive(Clone)]
struct Particula {
    pos: Pos2,
    vel: Vec2,
    massa: f32,
    rastro: VecDeque<Pos2>,
    angulo_jato: f32,
    materia_consumida_bn: f32,
}

impl Particula {
    fn nova(pos: Pos2, vel: Vec2, massa: f32) -> Self {
        Self {
            pos,
            vel,
            massa,
            rastro: VecDeque::with_capacity(TAMANHO_RASTRO),
            angulo_jato: 0.65,
            materia_consumida_bn: 0.0,
        }
    }

    fn estagio(&self) -> EstagioCorpo {
        if self.massa >= MASSA_BURACO_NEGRO {
            EstagioCorpo::BuracoNegro
        } else if self.massa >= MASSA_ESTRELA_NEUTRONS {
            EstagioCorpo::EstrelaDeNeutrons
        } else if self.massa >= MASSA_ESTRELA {
            EstagioCorpo::Estrela
        } else {
            EstagioCorpo::Materia
        }
    }

    fn eh_estrela(&self) -> bool {
        self.massa >= MASSA_ESTRELA
    }

    fn raio(&self) -> f32 {
        match self.estagio() {
            EstagioCorpo::Materia | EstagioCorpo::Estrela => {
                (2.4 + (1.0 + self.massa).ln() * 2.1).clamp(2.8, 19.0)
            }
            EstagioCorpo::EstrelaDeNeutrons => {
                (11.0 + (self.massa - MASSA_ESTRELA_NEUTRONS).sqrt() * 0.14).clamp(11.0, 21.0)
            }
            EstagioCorpo::BuracoNegro => {
                let k = ((self.massa - MASSA_BURACO_NEGRO) / (MASSA_MAXIMA - MASSA_BURACO_NEGRO)).clamp(0.0, 1.0);
                15.0 + k * 23.0
            }
        }
    }

    fn disco_acrecacao(&self) -> (f32, f32, f32) {
        let excesso = (self.massa - MASSA_BURACO_NEGRO).max(0.0);
        let fator_massa = (excesso / 900.0).clamp(0.0, 1.0);
        let fator_consumo = (self.materia_consumida_bn / 400.0).clamp(0.0, 1.0);
        let forca = (0.18 + fator_massa * 0.55 + fator_consumo * 0.27).clamp(0.18, 1.0);
        let raio_externo = self.raio() * (1.7 + forca * 2.4);
        let espessura = (2.2 + forca * 7.5).clamp(2.2, 10.0);
        (raio_externo, espessura, forca)
    }

    fn aparencia(&self) -> (Color32, f32) {
        match self.estagio() {
            EstagioCorpo::Materia => {
                if self.massa < 8.0 {
                    let t = (self.massa / 8.0).clamp(0.0, 1.0);
                    let cor = Color32::from_rgb(
                        (70.0 + t * 80.0) as u8,
                        (200.0 + t * 40.0) as u8,
                        255,
                    );
                    (cor, 0.25 + t * 0.25)
                } else {
                    let t = ((self.massa - 8.0) / (MASSA_ESTRELA - 8.0)).clamp(0.0, 1.0);
                    let cor = Color32::from_rgb(
                        (150.0 + t * 105.0) as u8,
                        (180.0 + t * 40.0) as u8,
                        (255.0 - t * 120.0) as u8,
                    );
                    (cor, 0.5 + t * 0.5)
                }
            }
            EstagioCorpo::Estrela => {
                let t = ((self.massa - MASSA_ESTRELA) / 450.0).clamp(0.0, 1.0);
                let cor = if t < 0.5 {
                    let k = t * 2.0;
                    Color32::from_rgb(255, (220.0 - k * 50.0) as u8, (130.0 - k * 80.0) as u8)
                } else {
                    let k = (t - 0.5) * 2.0;
                    Color32::from_rgb(
                        (255.0 - k * 45.0) as u8,
                        (170.0 + k * 75.0) as u8,
                        (50.0 + k * 205.0) as u8,
                    )
                };
                let intensidade = (1.1 + ((self.massa - MASSA_ESTRELA) / 200.0)).clamp(1.1, 2.6);
                (cor, intensidade)
            }
            EstagioCorpo::EstrelaDeNeutrons => (Color32::from_rgb(130, 235, 255), 2.3),
            EstagioCorpo::BuracoNegro => (Color32::from_rgb(255, 145, 55), 2.6),
        }
    }
}

struct Destroco {
    pos: Pos2,
    vel: Vec2,
    vida: f32,
    vida_max: f32,
    cor: Color32,
}

pub struct MeuApp {
    particulas: Vec<Particula>,
    destrocos: Vec<Destroco>,
    ferramenta: Ferramenta,
    cam_offset: Vec2,
    cam_zoom: f32,
    inicio_arrasto_mundo: Option<Pos2>,
    ultimo_spawn_materia: f64,
    semente_rng: u32,
    audio: som::MotorAudio,
    som_ativo: bool,
    fps_suavizado: f32,
    aceleracoes: Vec<Vec2>,
    removidas: Vec<bool>,
    cursor_mundo: Pos2,
    cursor_ativo: bool,
    menu_lan_aberto: bool,
    lista_servers_aberta: bool,
    lan: lan::RedeLan,
}

impl Default for MeuApp {
    fn default() -> Self {
        let mut app = Self {
            particulas: Vec::with_capacity(MAX_PARTICULAS),
            destrocos: Vec::with_capacity(MAX_DESTROCOS),
            ferramenta: Ferramenta::Cursor,
            cam_offset: Vec2::ZERO,
            cam_zoom: 1.0,
            inicio_arrasto_mundo: None,
            ultimo_spawn_materia: 0.0,
            semente_rng: 42,
            audio: som::MotorAudio::novo(),
            som_ativo: true,
            fps_suavizado: 60.0,
            aceleracoes: Vec::with_capacity(MAX_PARTICULAS),
            removidas: Vec::with_capacity(MAX_PARTICULAS),
            cursor_mundo: Pos2::ZERO,
            cursor_ativo: false,
            menu_lan_aberto: false,
            lista_servers_aberta: false,
            lan: lan::RedeLan::default(),
        };
        app.reiniciar_sistema();
        app
    }
}

impl MeuApp {
    fn reiniciar_sistema(&mut self) {
        self.particulas.clear();
        self.destrocos.clear();
        self.cam_offset = Vec2::ZERO;
        self.cam_zoom = 1.0;

        self.particulas.push(Particula::nova(Pos2::ZERO, Vec2::ZERO, 260.0));
        self.gerar_orbita_ao_redor_maior(22);
    }

    fn mundo_para_tela(&self, pos_mundo: Pos2, centro_tela: Pos2) -> Pos2 {
        centro_tela + (pos_mundo.to_vec2() + self.cam_offset) * self.cam_zoom
    }

    fn tela_para_mundo(&self, pos_tela: Pos2, centro_tela: Pos2) -> Pos2 {
        ((pos_tela - centro_tela) / self.cam_zoom - self.cam_offset).to_pos2()
    }

    fn tocar_efeito(&self, freq_ini: f32, freq_fim: f32, duracao: f32, volume: f32) {
        if self.som_ativo {
            self.audio.tocar(freq_ini, freq_fim, duracao, volume);
        }
    }

    fn proximo_aleatorio(&mut self) -> f32 {
        self.semente_rng = self.semente_rng.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.semente_rng as f32) / (u32::MAX as f32)
    }

    fn gerar_orbita_ao_redor_maior(&mut self, quantidade: usize) {
        let (centro_massa, vel_base, massa_estrela) = self
            .particulas
            .iter()
            .max_by(|a, b| a.massa.total_cmp(&b.massa))
            .map(|p| (p.pos, p.vel, p.massa))
            .unwrap_or((Pos2::ZERO, Vec2::ZERO, 260.0));

        let g_const = 95.0;

        for _ in 0..quantidade {
            if self.particulas.len() >= MAX_PARTICULAS {
                self.particulas.remove(0);
            }
            let angulo = self.proximo_aleatorio() * std::f32::consts::TAU;
            let distancia = 65.0 + self.proximo_aleatorio() * 170.0;
            let pos = centro_massa + Vec2::angled(angulo) * distancia;

            let vel_orbital = ((g_const * massa_estrela) / distancia).sqrt();
            let direcao_tangente = Vec2::new(-angulo.sin(), angulo.cos());
            let massa = 1.0 + self.proximo_aleatorio() * 3.5;

            self.particulas
                .push(Particula::nova(pos, vel_base + direcao_tangente * vel_orbital, massa));
        }
    }

    fn emitir_destrocos(&mut self, pos: Pos2, vel_base: Vec2, quantidade: usize, cor: Color32) {
        for _ in 0..quantidade {
            if self.destrocos.len() >= MAX_DESTROCOS {
                self.destrocos.remove(0);
            }
            let ang = self.proximo_aleatorio() * std::f32::consts::TAU;
            let vel_extra = 35.0 + self.proximo_aleatorio() * 150.0;
            let vida = 0.25 + self.proximo_aleatorio() * 0.45;

            self.destrocos.push(Destroco {
                pos,
                vel: vel_base * 0.4 + Vec2::angled(ang) * vel_extra,
                vida,
                vida_max: vida,
                cor,
            });
        }
    }

    fn emitir_jato_pulsar(&mut self, pos: Pos2, vel: Vec2, angulo: f32, raio: f32) {
        let dir = Vec2::angled(angulo);
        for sinal in [-1.0_f32, 1.0_f32] {
            let dispersao = (self.proximo_aleatorio() - 0.5) * 0.14;
            let velocidade = 260.0 + self.proximo_aleatorio() * 140.0;
            if self.destrocos.len() >= MAX_DESTROCOS {
                self.destrocos.remove(0);
            }
            let v_dir = Vec2::angled(angulo + dispersao) * sinal;
            self.destrocos.push(Destroco {
                pos: pos + dir * (raio * sinal),
                vel: vel * 0.2 + v_dir * velocidade,
                vida: 0.24,
                vida_max: 0.24,
                cor: Color32::from_rgb(155, 242, 255),
            });
        }
    }

    fn enviar_ou_aplicar_acao(&mut self, acao: lan::AcaoRemota) {
        if self.lan.papel == lan::PapelLan::Cliente {
            self.lan.enviar_acao(acao);
        } else {
            self.aplicar_acao(acao);
        }
    }

    fn aplicar_acao(&mut self, acao: lan::AcaoRemota) {
        match acao {
            lan::AcaoRemota::Orbita { quantidade } => {
                self.gerar_orbita_ao_redor_maior(quantidade as usize);
                self.tocar_efeito(300.0, 880.0, 0.22, 0.20);
            }
            lan::AcaoRemota::Reset => {
                self.reiniciar_sistema();
                self.tocar_efeito(220.0, 90.0, 0.22, 0.20);
            }
            lan::AcaoRemota::CriarParticula { pos, vel, massa } => {
                if self.particulas.len() >= MAX_PARTICULAS { self.particulas.remove(0); }
                self.particulas.push(Particula::nova(pos, vel, massa.clamp(0.1, MASSA_MAXIMA)));
                self.tocar_efeito(420.0, 140.0, 0.16, 0.20);
            }
            lan::AcaoRemota::CriarMateria { pos } => {
                if self.particulas.len() >= MAX_PARTICULAS { self.particulas.remove(0); }
                let ang = self.proximo_aleatorio() * std::f32::consts::TAU;
                let offset = Vec2::angled(ang) * (self.proximo_aleatorio() * 12.0);
                let vel_inicial = Vec2::angled(ang + 1.57) * 35.0;
                self.particulas.push(Particula::nova(pos + offset, vel_inicial, 6.0));
                self.tocar_efeito(620.0, 920.0, 0.07, 0.12);
            }
        }
    }

}

fn desenhar_icone_botao(painter: &egui::Painter, rect: Rect, ferramenta: Ferramenta, cor: Color32) {
    let c = rect.center();
    let stroke = Stroke::new(1.8_f32, cor);

    match ferramenta {
        Ferramenta::Cursor => {
            let p1 = c + Vec2::new(-5.0, -7.0);
            let p2 = c + Vec2::new(-5.0, 6.0);
            let p3 = c + Vec2::new(-1.0, 2.0);
            let p4 = c + Vec2::new(4.0, 7.0);
            let p5 = c + Vec2::new(6.0, 5.0);
            let p6 = c + Vec2::new(1.0, 0.0);
            let p7 = c + Vec2::new(6.0, -1.0);
            painter.add(egui::Shape::closed_line(vec![p1, p2, p3, p4, p5, p6, p7], stroke));
        }
        Ferramenta::Camera => {
            painter.circle_stroke(c, 5.5, stroke);
            painter.line_segment([c + Vec2::new(-9.0, 0.0), c + Vec2::new(9.0, 0.0)], stroke);
            painter.line_segment([c + Vec2::new(0.0, -9.0), c + Vec2::new(0.0, 9.0)], stroke);
        }
        Ferramenta::GerarMateria => {
            painter.circle_filled(c, 3.0, cor);
            painter.circle_stroke(c, 7.5, Stroke::new(1.3_f32, cor));
            painter.line_segment([c + Vec2::new(-10.0, 0.0), c + Vec2::new(10.0, 0.0)], stroke);
            painter.line_segment([c + Vec2::new(0.0, -10.0), c + Vec2::new(0.0, 10.0)], stroke);
        }
    }
}

impl eframe::App for MeuApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(target_os = "android")]
        ctx.request_repaint_after(Duration::from_millis(33));
        #[cfg(not(target_os = "android"))]
        ctx.request_repaint_after(Duration::from_millis(8));

        let tempo_atual = ctx.input(|i| i.time);
        let dt_bruto = ctx.input(|i| i.unstable_dt).max(0.001);
        let dt = dt_bruto.min(0.04);

        let fps_atual = 1.0 / dt_bruto;
        self.fps_suavizado = self.fps_suavizado * 0.92 + fps_atual * 0.08;

        let painel_escuro = egui::Frame::NONE.fill(Color32::from_rgb(8, 10, 18));
        let tela_rect = ctx.screen_rect();
        let centro_tela = tela_rect.center();

        // O marcador representa o centro da câmera no mundo, não o mouse/toque.
        // Pela transformação mundo->tela, o centro da câmera corresponde a -cam_offset.
        self.cursor_mundo = Pos2::new(-self.cam_offset.x, -self.cam_offset.y);
        self.cursor_ativo = self.lan.esta_online();
        self.lan.atualizar_cursor(self.cursor_mundo, self.cursor_ativo);
        let acoes_rede = self.lan.tick_sync(&mut self.particulas);
        for acao in acoes_rede { self.aplicar_acao(acao); }

        // O cliente apenas prevê o movimento entre snapshots; a física continua no host.
        if self.lan.papel == lan::PapelLan::Cliente {
            for p in &mut self.particulas {
                p.pos += p.vel * dt;
                if p.estagio() == EstagioCorpo::EstrelaDeNeutrons { p.angulo_jato += dt * 1.4; }
            }
        }

        // 1. HUD Superior
        let ping_online = self.lan.esta_online();
        let ping_ms = self.lan.ping_ms();
        let (texto_ping, cor_ping) = match ping_ms {
            Some(ms) if ms <= 80 => (format!("PING: {ms} ms"), Color32::from_rgb(70, 230, 130)),
            Some(ms) if ms <= 180 => (format!("PING: {ms} ms"), Color32::from_rgb(255, 205, 65)),
            Some(ms) if ms == u32::MAX => ("PING: timeout".to_string(), Color32::from_rgb(255, 75, 75)),
            Some(ms) => (format!("PING: {ms} ms"), Color32::from_rgb(255, 75, 75)),
            None => ("PING: --".to_string(), Color32::from_rgb(255, 205, 65)),
        };
        egui::Area::new(egui::Id::new("hud_superior"))
            .fixed_pos(Pos2::new(12.0, 40.0))
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button(" +Órbita ").clicked() {
                        self.enviar_ou_aplicar_acao(lan::AcaoRemota::Orbita { quantidade: 15 });
                    }
                    if ui.button(" Reset ").clicked() {
                        self.enviar_ou_aplicar_acao(lan::AcaoRemota::Reset);
                    }
                    let texto_som = if self.som_ativo { " Som: ON " } else { " Som: OFF " };
                    if ui.button(texto_som).clicked() {
                        self.som_ativo = !self.som_ativo;
                        self.audio.definir_ativo(self.som_ativo);
                    }
                    if ui.button(" LAN ").clicked() {
                        self.menu_lan_aberto = !self.menu_lan_aberto;
                    }
                    ui.label(
                        egui::RichText::new(format!("FPS: {:.0}", self.fps_suavizado))
                            .color(Color32::from_rgb(0, 255, 180))
                            .strong(),
                    );
                    if ping_online {
                        ui.label(egui::RichText::new(texto_ping.clone()).color(cor_ping).strong());
                    }
                });
            });

        if self.menu_lan_aberto {
            let erro_udp = self.lan.ultimo_erro_udp.lock().ok().and_then(|g| g.clone());
            egui::Window::new("Modo LAN Local")
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label(format!("Status: {}", self.lan.status));
                    if let Some(ref err) = erro_udp {
                        ui.colored_label(Color32::from_rgb(255, 180, 90), format!("Aviso UDP: {}", err));
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Hospedar").clicked() {
                            self.lan.iniciar_host();
                        }
                        if ui.button("Servers LAN").clicked() {
                            self.lan.iniciar_busca_servidores();
                            self.lista_servers_aberta = true;
                        }
                        if ui.button("Desconectar").clicked() {
                            self.lan.parar();
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("IP Host:");
                        ui.text_edit_singleline(&mut self.lan.ip_host_manual);
                        if ui.button("Conectar IP").clicked() {
                            self.lan.conectar_ip_manual();
                        }
                    });
                    if self.lan.esta_online() {
                        ui.separator();
                        ui.label(format!("Jogadores: {}", self.lan.jogadores().len()));
                        for jogador in self.lan.jogadores() {
                            let cor = Color32::from_rgb(jogador.cor[0], jogador.cor[1], jogador.cor[2]);
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("●").color(cor).strong());
                                let nome = if jogador.host { "HOST".to_string() } else { format!("JOGADOR {}", jogador.id) };
                                ui.label(nome);
                                match jogador.ping_ms {
                                    Some(ms) if ms == u32::MAX => { ui.label("timeout"); }
                                    Some(ms) => { ui.label(format!("{ms} ms")); }
                                    None => {}
                                }
                            });
                        }
                    }
                });
        }

        if self.lista_servers_aberta {
            let mut acao_conectar: Option<SocketAddr> = None;
            egui::Window::new("Servidores LAN Encontrados")
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        if ui.button("Atualizar").clicked() {
                            self.lan.iniciar_busca_servidores();
                        }
                        if ui.button("Fechar").clicked() {
                            self.lista_servers_aberta = false;
                        }
                    });
                    ui.separator();

                    let agora = Instant::now();
                    if let Ok(servidores) = self.lan.servidores.lock() {
                        if servidores.is_empty() {
                            ui.label("Nenhum host encontrado ainda.");
                        } else {
                            for srv in servidores.iter() {
                                let idade = agora.duration_since(srv.ultimo_visto).as_secs();
                                ui.horizontal(|ui| {
                                    ui.label(format!("{} ({} corpos, {}s)", srv.addr, srv.corpos, idade));
                                    if ui.button("Conectar").clicked() {
                                        acao_conectar = Some(srv.addr);
                                    }
                                });
                            }
                        }
                    }
                });
            if let Some(addr) = acao_conectar {
                self.lan.conectar_servidor(addr);
                self.lista_servers_aberta = false;
            }
        }

        // Controles de Zoom flutuantes (quando a ferramenta Câmera estiver ativa)
        if self.ferramenta == Ferramenta::Camera {
            egui::Area::new(egui::Id::new("hud_zoom"))
                .fixed_pos(Pos2::new(tela_rect.right() - 56.0, centro_tela.y - 60.0))
                .show(ctx, |ui| {
                    ui.vertical(|ui| {
                        if ui.add_sized([40.0, 40.0], egui::Button::new(" + ")).clicked() {
                            self.cam_zoom = (self.cam_zoom * 1.25).clamp(0.15, 5.0);
                        }
                        ui.add_space(6.0);
                        if ui.add_sized([40.0, 40.0], egui::Button::new(" - ")).clicked() {
                            self.cam_zoom = (self.cam_zoom / 1.25).clamp(0.15, 5.0);
                        }
                        ui.add_space(6.0);
                        if ui.add_sized([40.0, 32.0], egui::Button::new("1x")).clicked() {
                            self.cam_zoom = 1.0;
                            self.cam_offset = Vec2::ZERO;
                        }
                    });
                });
        }

        // 2. Barra Inferior com os 3 Botões
        egui::Area::new(egui::Id::new("barra_inferior"))
            .anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -24.0))
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(Color32::from_rgba_unmultiplied(18, 22, 36, 230))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(45, 55, 85)))
                    .corner_radius(16.0)
                    .inner_margin(8.0)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let botoes = [
                                (Ferramenta::Cursor, "Cursor"),
                                (Ferramenta::Camera, "Câmera"),
                                (Ferramenta::GerarMateria, "Matéria"),
                            ];

                            for (modo, nome) in botoes {
                                let ativo = self.ferramenta == modo;
                                let cor_fundo = if ativo {
                                    Color32::from_rgb(0, 140, 130)
                                } else {
                                    Color32::from_rgb(26, 32, 50)
                                };
                                let cor_texto = if ativo { Color32::WHITE } else { Color32::LIGHT_GRAY };

                                let (rect, resp) =
                                    ui.allocate_exact_size(Vec2::new(92.0, 46.0), Sense::click());

                                ui.painter().rect_filled(rect, 10.0, cor_fundo);

                                let icon_rect = Rect::from_center_size(
                                    Pos2::new(rect.center().x, rect.top() + 15.0),
                                    Vec2::splat(20.0),
                                );
                                desenhar_icone_botao(ui.painter(), icon_rect, modo, cor_texto);

                                ui.painter().text(
                                    Pos2::new(rect.center().x, rect.bottom() - 10.0),
                                    egui::Align2::CENTER_CENTER,
                                    nome,
                                    egui::FontId::proportional(11.5),
                                    cor_texto,
                                );

                                if resp.clicked() {
                                    self.ferramenta = modo;
                                    self.inicio_arrasto_mundo = None;
                                    self.tocar_efeito(520.0, 680.0, 0.08, 0.14);
                                }
                            }
                        });
                    });
            });

        // 3. Painel Principal da Simulação Espacial
        egui::CentralPanel::default().frame(painel_escuro).show(ctx, |ui| {
            let rect = ui.max_rect();
            let resposta = ui.allocate_rect(rect, Sense::click_and_drag());
            let zoom_delta = ctx.input(|i| i.zoom_delta());
            let scroll_y = ctx.input(|i| i.raw_scroll_delta.y);
            if (zoom_delta - 1.0).abs() > 0.001 {
                self.cam_zoom = (self.cam_zoom * zoom_delta).clamp(0.15, 5.0);
            } else if scroll_y.abs() > 0.1 {
                let fator = if scroll_y > 0.0 { 1.12 } else { 0.89 };
                self.cam_zoom = (self.cam_zoom * fator).clamp(0.15, 5.0);
            }

            match self.ferramenta {
                Ferramenta::Cursor => {
                    if resposta.drag_started() {
                        if let Some(pos_tela) = resposta.interact_pointer_pos() {
                            self.inicio_arrasto_mundo = Some(self.tela_para_mundo(pos_tela, centro_tela));
                        }
                    }

                    if resposta.drag_stopped() {
                        if let (Some(inicio_mundo), Some(fim_tela)) =
                            (self.inicio_arrasto_mundo.take(), ui.input(|i| i.pointer.interact_pos()))
                        {
                            let fim_mundo = self.tela_para_mundo(fim_tela, centro_tela);
                            let impulso = (inicio_mundo - fim_mundo) * 2.4;

                            self.enviar_ou_aplicar_acao(lan::AcaoRemota::CriarParticula {
                                pos: inicio_mundo,
                                vel: impulso,
                                massa: 3.5,
                            });
                        }
                    }
                }

                Ferramenta::Camera => {
                    if resposta.dragged() {
                        self.cam_offset += resposta.drag_delta() / self.cam_zoom;
                    }
                }

                Ferramenta::GerarMateria => {
                    let pressionado = resposta.clicked() || resposta.dragged();
                    if pressionado && (tempo_atual - self.ultimo_spawn_materia) > 0.045 {
                        if let Some(pos_tela) = resposta.interact_pointer_pos() {
                            self.ultimo_spawn_materia = tempo_atual;
                            let pos_mundo = self.tela_para_mundo(pos_tela, centro_tela);

                            self.enviar_ou_aplicar_acao(lan::AcaoRemota::CriarMateria { pos: pos_mundo });
                        }
                    }
                }
            }

            // 4. Física Gravitacional Universal
            let mut tocou_fusao = false;
            let mut tocou_ignicao = false;
            let mut tocou_colisao = false;

            if self.lan.papel != lan::PapelLan::Cliente {
                let n = self.particulas.len();
                let mut aceleracoes = std::mem::take(&mut self.aceleracoes);
                aceleracoes.resize(n, Vec2::ZERO);
                aceleracoes.fill(Vec2::ZERO);
                let g_const = 95.0;

                for i in 0..n {
                    for j in (i + 1)..n {
                        let delta = self.particulas[j].pos - self.particulas[i].pos;
                        let dist_sq = delta.length_sq().max(140.0);
                        let dist = dist_sq.sqrt();
                        let dir = delta / dist;

                        let forca = g_const / dist_sq;
                        aceleracoes[i] += dir * (forca * self.particulas[j].massa);
                        aceleracoes[j] -= dir * (forca * self.particulas[i].massa);
                    }
                }

                for i in 0..n {
                    let p = &mut self.particulas[i];
                    p.vel += aceleracoes[i] * dt;
                    p.pos += p.vel * dt;
                    if p.estagio() == EstagioCorpo::EstrelaDeNeutrons {
                        p.angulo_jato += dt * 1.4;
                    }

                    if p.rastro.len() >= TAMANHO_RASTRO {
                        p.rastro.pop_front();
                    }
                    p.rastro.push_back(p.pos);
                }

                self.aceleracoes = aceleracoes;

                // 5. Colisão, Fusão, Ignição Estelar e Destroços
                let mut removidas = std::mem::take(&mut self.removidas);
                removidas.resize(n, false);
                removidas.fill(false);
                let mut novas_particulas: Vec<Particula> = Vec::with_capacity(8);

                for i in 0..n {
                    if removidas[i] {
                        continue;
                    }
                    for j in (i + 1)..n {
                        if removidas[j] {
                            continue;
                        }

                        // Copia apenas os dados necessários; evita manter referências aos corpos
                        // enquanto a rotina de colisão altera partículas e destroços.
                        let a = &self.particulas[i];
                        let dados_a = (a.pos, a.vel, a.massa, a.angulo_jato, a.materia_consumida_bn, a.eh_estrela(), a.estagio(), a.raio());
                        let b = &self.particulas[j];
                        let dados_b = (b.pos, b.vel, b.massa, b.angulo_jato, b.materia_consumida_bn, b.eh_estrela(), b.estagio(), b.raio());
                        let (pos_a, vel_a, massa_a, angulo_a, consumida_a, estrela_a, estagio_a, raio_a) = dados_a;
                        let (pos_b, vel_b, massa_b, _angulo_b, consumida_b, estrela_b, estagio_b, raio_b) = dados_b;
                        let dist = pos_a.distance(pos_b);
                        let soma_raios = raio_a + raio_b;

                        if dist < soma_raios {
                            let vel_relativa = (vel_a - vel_b).length();
                            let massa_original = massa_a + massa_b;
                            let massa_total = massa_original.min(MASSA_MAXIMA);
                            let pos_impacto = Pos2::new(
                                (pos_a.x * massa_a + pos_b.x * massa_b) / massa_original,
                                (pos_a.y * massa_a + pos_b.y * massa_b) / massa_original,
                            );
                            let vel_centro_massa = (vel_a * massa_a + vel_b * massa_b) / massa_original;

                            let antes_era_estrela = estrela_a || estrela_b;
                            let est_antes = estagio_a.max_estagio(estagio_b);
                            let absorvida = massa_a.min(massa_b);

                            removidas[i] = true;
                            removidas[j] = true;

                            if vel_relativa > 330.0 && !antes_era_estrela && massa_total > 4.0 {
                                self.emitir_destrocos(
                                    pos_impacto,
                                    vel_centro_massa,
                                    14,
                                    Color32::from_rgb(255, 190, 80),
                                );

                                let perp = Vec2::new(-vel_centro_massa.y, vel_centro_massa.x).normalized();
                                let metade = (massa_total * 0.45).max(1.0);
                                novas_particulas.push(Particula::nova(
                                    pos_impacto + perp * 6.0,
                                    vel_centro_massa + perp * 75.0,
                                    metade,
                                ));
                                novas_particulas.push(Particula::nova(
                                    pos_impacto - perp * 6.0,
                                    vel_centro_massa - perp * 75.0,
                                    metade,
                                ));
                                tocou_colisao = true;
                            } else {
                                let mut nova = Particula::nova(pos_impacto, vel_centro_massa, massa_total);
                                nova.angulo_jato = angulo_a;
                                nova.materia_consumida_bn = consumida_a
                                    + consumida_b
                                    + if nova.estagio() == EstagioCorpo::BuracoNegro { absorvida } else { 0.0 };

                                let mudou_estagio = nova.estagio() != est_antes;
                                let virou_estrela_agora = !antes_era_estrela && massa_total >= MASSA_ESTRELA;
                                let (cor_fusao, _) = nova.aparencia();

                                self.emitir_destrocos(
                                    pos_impacto,
                                    vel_centro_massa,
                                    if mudou_estagio || virou_estrela_agora { 24 } else { 6 },
                                    cor_fusao,
                                );

                                novas_particulas.push(nova);

                                if mudou_estagio || virou_estrela_agora {
                                    tocou_ignicao = true;
                                } else {
                                    tocou_fusao = true;
                                }
                            }
                            break;
                        }
                    }
                }

                if removidas.iter().any(|&r| r) {
                    let mut idx = 0;
                    self.particulas.retain(|_| {
                        let manter = !removidas[idx];
                        idx += 1;
                        manter
                    });
                    for nova in novas_particulas {
                        if self.particulas.len() < MAX_PARTICULAS {
                            self.particulas.push(nova);
                        }
                    }
                }
                self.removidas = removidas;

                if tocou_ignicao {
                    self.tocar_efeito(220.0, 880.0, 0.35, 0.25);
                } else if tocou_colisao {
                    self.tocar_efeito(780.0, 110.0, 0.14, 0.18);
                } else if tocou_fusao {
                    self.tocar_efeito(130.0, 310.0, 0.14, 0.16);
                }
            }

            // Emissão de pulsares no host; o cliente apenas recebe o estado autoritativo.
            if self.lan.papel != lan::PapelLan::Cliente {
                let total = self.particulas.len();
                for i in 0..total {
                    let dados = {
                        let p = &self.particulas[i];
                        if p.estagio() == EstagioCorpo::EstrelaDeNeutrons {
                            Some((p.pos, p.vel, p.angulo_jato, p.raio()))
                        } else { None }
                    };
                    if let Some((pos, vel, angulo, raio)) = dados {
                        if self.proximo_aleatorio() < CHANCE_JATO_PULSAR {
                            self.emitir_jato_pulsar(pos, vel, angulo, raio);
                        }
                    }
                }
            }

            // 6. Atualiza Destroços (o host calcula; o cliente não duplica a simulação).
            if self.lan.papel != lan::PapelLan::Cliente {
                for d in &mut self.destrocos {
                    d.pos += d.vel * dt;
                    d.vel *= 0.96;
                    d.vida -= dt;
                }
                self.destrocos.retain(|d| d.vida > 0.0);
            }

            // 7. Renderização
            let painter = ui.painter();

            if self.ferramenta == Ferramenta::Cursor {
                if let (Some(inicio_mundo), Some(atual_tela)) =
                    (self.inicio_arrasto_mundo, resposta.interact_pointer_pos())
                {
                    let inicio_tela = self.mundo_para_tela(inicio_mundo, centro_tela);
                    painter.circle_filled(inicio_tela, 5.0, Color32::from_rgb(0, 255, 200));
                    painter.line_segment(
                        [inicio_tela, atual_tela],
                        Stroke::new(2.0_f32, Color32::from_rgba_unmultiplied(0, 255, 200, 160)),
                    );
                }
            }

            for d in &self.destrocos {
                let pos_tela = self.mundo_para_tela(d.pos, centro_tela);
                if !rect.expand(40.0).contains(pos_tela) {
                    continue;
                }
                let alpha = ((d.vida / d.vida_max).clamp(0.0, 1.0) * 255.0) as u8;
                let cor = Color32::from_rgba_unmultiplied(d.cor.r(), d.cor.g(), d.cor.b(), alpha);
                painter.circle_filled(pos_tela, (2.0 * self.cam_zoom).max(1.2), cor);
            }

            for p in &self.particulas {
                let pos_tela = self.mundo_para_tela(p.pos, centro_tela);
                let raio_tela = (p.raio() * self.cam_zoom).max(2.0);
                let (cor, brilho) = p.aparencia();

                if p.rastro.len() >= 2 {
                    let espessura = (raio_tela * 0.45).clamp(1.2, 4.5);
                    let cor_rastro = Color32::from_rgba_unmultiplied(cor.r(), cor.g(), cor.b(), 95);
                    let mut anterior: Option<Pos2> = None;
                    for ponto in &p.rastro {
                        let atual = self.mundo_para_tela(*ponto, centro_tela);
                        if let Some(inicio) = anterior {
                            painter.line_segment([inicio, atual], Stroke::new(espessura, cor_rastro));
                        }
                        anterior = Some(atual);
                    }
                }

                if !rect.expand(raio_tela * 5.0).contains(pos_tela) {
                    continue;
                }

                match p.estagio() {
                    EstagioCorpo::EstrelaDeNeutrons => {
                        let dir = Vec2::angled(p.angulo_jato);
                        let comp = raio_tela * 4.2;
                        painter.line_segment(
                            [pos_tela - dir * comp, pos_tela + dir * comp],
                            Stroke::new(
                                (2.6 * self.cam_zoom).max(1.5),
                                Color32::from_rgba_unmultiplied(120, 235, 255, 165),
                            ),
                        );
                        painter.circle_filled(
                            pos_tela,
                            raio_tela * 2.2,
                            Color32::from_rgba_unmultiplied(110, 210, 255, 55),
                        );
                        painter.circle_filled(pos_tela, raio_tela, Color32::WHITE);
                    }
                    EstagioCorpo::BuracoNegro => {
                        let (r_disco, espessura, forca) = p.disco_acrecacao();
                        let alpha = (forca * 210.0) as u8;
                        painter.circle_stroke(
                            pos_tela,
                            r_disco * self.cam_zoom,
                            Stroke::new(
                                (espessura * self.cam_zoom).max(1.2),
                                Color32::from_rgba_unmultiplied(255, 150, 50, alpha),
                            ),
                        );
                        painter.circle_stroke(
                            pos_tela,
                            raio_tela * 1.15,
                            Stroke::new(2.0_f32, Color32::from_rgb(255, 210, 130)),
                        );
                        painter.circle_filled(pos_tela, raio_tela, Color32::BLACK);
                    }
                    EstagioCorpo::Estrela | EstagioCorpo::Materia => {
                        if p.eh_estrela() {
                            painter.circle_filled(
                                pos_tela,
                                raio_tela * (2.6 + brilho * 0.5),
                                Color32::from_rgba_unmultiplied(cor.r(), cor.g(), cor.b(), 18),
                            );
                            painter.circle_filled(
                                pos_tela,
                                raio_tela * (1.8 + brilho * 0.25),
                                Color32::from_rgba_unmultiplied(cor.r(), cor.g(), cor.b(), 45),
                            );
                            painter.circle_filled(
                                pos_tela,
                                raio_tela * 1.25,
                                Color32::from_rgba_unmultiplied(255, 255, 240, 90),
                            );
                        } else if p.massa > 5.0 {
                            painter.circle_filled(
                                pos_tela,
                                raio_tela * (1.5 + brilho * 0.4),
                                Color32::from_rgba_unmultiplied(cor.r(), cor.g(), cor.b(), 32),
                            );
                        }

                        painter.circle_filled(pos_tela, raio_tela, cor);
                    }
                }
            }

            // Marcadores de jogadores: cada pessoa mantém uma cor atribuída pelo host.
            for jogador in self.lan.jogadores() {
                if !jogador.ativo { continue; }
                let pos = self.mundo_para_tela(jogador.pos, centro_tela);
                if !rect.expand(24.0).contains(pos) { continue; }
                let cor = Color32::from_rgb(jogador.cor[0], jogador.cor[1], jogador.cor[2]);
                painter.circle_filled(pos, 10.0, Color32::from_rgba_unmultiplied(cor.r(), cor.g(), cor.b(), 45));
                painter.circle_stroke(pos, 7.0, Stroke::new(1.8, cor));
                // Símbolo simples de pessoa dentro do marcador.
                painter.circle_filled(pos + Vec2::new(0.0, -2.5), 2.0, Color32::WHITE);
                painter.line_segment(
                    [pos + Vec2::new(-3.0, 4.0), pos + Vec2::new(0.0, 0.5)],
                    Stroke::new(1.7, Color32::WHITE),
                );
                painter.line_segment(
                    [pos + Vec2::new(0.0, 0.5), pos + Vec2::new(3.0, 4.0)],
                    Stroke::new(1.7, Color32::WHITE),
                );
                let nome = if jogador.host { "HOST".to_string() } else { format!("P{}", jogador.id) };
                painter.text(
                    pos + Vec2::new(12.0, -10.0),
                    egui::Align2::LEFT_BOTTOM,
                    nome,
                    egui::FontId::proportional(10.5),
                    cor,
                );
            }
        });
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    let options = eframe::NativeOptions {
        android_app: Some(app),
        ..Default::default()
    };

    if let Err(erro) = eframe::run_native(
        "Orbital Sandbox",
        options,
        Box::new(|_cc| Ok(Box::new(MeuApp::default()))),
    ) {
        eprintln!("Falha ao iniciar Orbital Sandbox: {erro}");
    }
}
