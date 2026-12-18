
// This call the `use` keyword to bring the `io` module from the standard library into scope, allowing us to use its functions and types without having to prefix them with `std::io::`.
use std::io::{self, Write};

// This is a simple Rust program that prints "Hello, world!" to the console.
fn main() {
    // This is a comment, and it will not be printed
    println!("Hello, world!\n What is your name?"); // This is a function call that prints the string to the console

    // Read the user's name from the console
    let mut name = String::new(); // This is a mutable variable that will hold the user's name.
    print!("My name is "); // This is a function call that prints the string to the console without a newline at the end, allowing the user to enter their name on the same line.
    io::stdout().flush().unwrap(); // This is a function call that flushes the output buffer, ensuring that the previous print statement is displayed before the program waits for input.
    io::stdin().read_line(&mut name).expect("Failed to read line");  // This is a function call that reads a line of input from the console and stores it in the `name` variable.
    println!("Hello, {}!", name.trim()); // This is a function call that prints the user's name to the console, using the `trim()` method to remove any whitespace from the beginning and end of the string.
}