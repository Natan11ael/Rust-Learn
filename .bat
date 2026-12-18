<# :
@echo off
chcp 65001 >nul
powershell -NoProfile -ExecutionPolicy Bypass -Command "Invoke-Expression ([System.IO.File]::ReadAllText('%~f0'))"
exit /b
#>

$root = (Get-Location).Path
$currentDir = $root
$maxVisible = 6 # Máximo de itens exibidos simultaneamente

function Get-DirItems {
    param ($dir)
    $items = @()
    if ($dir -ne $root) {
        $items += [PSCustomObject]@{ Name = ".. (Voltar)"; Type = "Back"; Path = (Split-Path $dir -Parent); BatFile = $null }
    }

    $folders = Get-ChildItem -Path $dir -Directory | Sort-Object Name
    foreach ($f in $folders) {
        # Procura qualquer arquivo .bat na raiz da pasta do projeto
        $bat = Get-ChildItem -Path $f.FullName -Filter "*.bat" -File | Select-Object -First 1
        if ($null -ne $bat) {
            $items += [PSCustomObject]@{ Name = $f.Name; Type = "Project"; Path = $f.FullName; BatFile = $bat.Name }
        } else {
            $items += [PSCustomObject]@{ Name = $f.Name; Type = "Folder"; Path = $f.FullName; BatFile = $null }
        }
    }
    return $items
}

function Show-Menu {
    param ($dir, $items, $index, $offset)
    Clear-Host
    Write-Host "==========================================" -ForegroundColor Cyan
    Write-Host " NAVEGADOR DE PROJETOS" -ForegroundColor White
    Write-Host " Pasta: $dir" -ForegroundColor DarkGray
    Write-Host " [W/S ou Setas] Mover | [Enter] Abrir/Rodar | [Esc] Sair" -ForegroundColor Yellow
    Write-Host "==========================================" -ForegroundColor Cyan

    if ($items.Count -eq 0) {
        Write-Host "`n  (Nenhuma subpasta encontrada)`n" -ForegroundColor DarkGray
        return
    }

    if ($offset -gt 0) {
        Write-Host "   ..." -ForegroundColor DarkGray
    } else {
        Write-Host ""
    }

    $endIndex = [Math]::Min($offset + $maxVisible - 1, $items.Count - 1)

    for ($i = $offset; $i -le $endIndex; $i++) {
        $prefix = if ($i -eq $index) { " > " } else { "   " }
        $tag = switch ($items[$i].Type) {
            "Back"    { "[VOLTAR]" }
            "Project" { "[EXECUTAR]" }
            "Folder"  { "[PASTA]" }
        }
        $color = if ($i -eq $index) {
            if ($items[$i].Type -eq "Project") { "Green" } else { "Cyan" }
        } else { "Gray" }

        Write-Host ("{0}{1,-12} {2}" -f $prefix, $tag, $items[$i].Name) -ForegroundColor $color
    }

    if ($endIndex -lt ($items.Count - 1)) {
        Write-Host "   ..." -ForegroundColor DarkGray
    } else {
        Write-Host ""
    }
}

$selectedIndex = 0
$scrollOffset = 0

while ($true) {
    $menuItems = Get-DirItems -dir $currentDir

    if ($menuItems.Count -le $maxVisible) {
        $scrollOffset = 0
    } else {
        if ($selectedIndex -lt $scrollOffset) {
            $scrollOffset = $selectedIndex
        } elseif ($selectedIndex -ge ($scrollOffset + $maxVisible)) {
            $scrollOffset = $selectedIndex - $maxVisible + 1
        }
    }

    Show-Menu -dir $currentDir -items $menuItems -index $selectedIndex -offset $scrollOffset
    $key = [System.Console]::ReadKey($true)

    switch ($key.Key) {
        { $_ -in 'UpArrow', 'W' } {
            if ($menuItems.Count -gt 0) {
                $selectedIndex = ($selectedIndex - 1 + $menuItems.Count) % $menuItems.Count
            }
        }
        { $_ -in 'DownArrow', 'S' } {
            if ($menuItems.Count -gt 0) {
                $selectedIndex = ($selectedIndex + 1) % $menuItems.Count
            }
        }
        'Enter' {
            if ($menuItems.Count -eq 0) { continue }
            $chosen = $menuItems[$selectedIndex]

            if ($chosen.Type -eq "Back" -or $chosen.Type -eq "Folder") {
                $currentDir = $chosen.Path
                $selectedIndex = 0
                $scrollOffset = 0
            }
            elseif ($chosen.Type -eq "Project") {
                Clear-Host
                Write-Host "Executando: $($chosen.Name) ($($chosen.BatFile))...`n" -ForegroundColor Green
                Push-Location $chosen.Path
                cmd /c "`"$($chosen.BatFile)`""
                Pop-Location
                Write-Host "`n==========================================" -ForegroundColor Cyan
                Write-Host "Execucao finalizada. Pressione qualquer tecla para voltar ao menu..." -ForegroundColor Yellow
                [System.Console]::ReadKey($true) | Out-Null
            }
        }
        'Escape' {
            Clear-Host
            exit
        }
    }
}
