
// This call the `use` keyword to bring the `io` module from the standard library into scope, allowing us to use its functions and types without having to prefix them with `std::io::`.
use std::io::{self, Write};

//
// This is a simple Rust program that demonstrates the use of variables and basic input/output operations.
fn main() {
    // This litte script gets the user's name and greets them, then presents a menu of options related to variables in Rust.
    let mut _in = String::new();
    println!("-- Variables --");
    println!("1. Numbers\n2. Strings\n3. Booleans\n4. Arrays\n5. Tuples\n6. Constants\n7. Shadowing\n8. Scope and Lifetime");
    print!("\nSelect a Option: ");
    io::stdout().flush().unwrap();
    io::stdin()
        .read_line(&mut _in)
        .expect("[Invalid input]: Failed to read line");
    let _opc: i32 = _in.trim().parse::<i32>().expect("[Invalid input]: Not a number\n") - 1; // This is a variable that holds the user's selected option, which is parsed from the input string and converted to an integer. The `trim()` method is used to remove any whitespace from the beginning and end of the string, and the `parse()` method is used to convert the string to an integer. If the input is not a valid number, an error message will be displayed.
    //
    // This is a match statement that checks the value of the `_opc` variable and executes the corresponding block of code based on the selected option.
    match _opc {
        //
        // This option demonstrates the use of numbers in Rust. It declares a variable `x` and assigns it the value of 5, then prints the value of `x` to the console.
        0 => {
            let x = 5;
            println!("x = {}", x);
        },

        // This option demonstrates the use of strings in Rust. It declares a variable `name` and assigns it the value of "Alice", then prints the value of `name` to the console.
        1 => {
            let name = "Alice";
            println!("name = {}", name);
        },

        // This option demonstrates the use of booleans in Rust. It declares a variable `is_true` and assigns it the value of `true`, then prints the value of `is_true` to the console.
        2 => {
            let is_true = true;
            println!("is_true = {}", is_true);
        },

        // This option demonstrates the use of arrays in Rust. It declares a variable `arr` and assigns it an array of integers, then prints the value of `arr` to the console.
        3 => {
            let arr = [1, 2, 3, 4, 5];
            println!("arr = {:?}", arr);
        },

        // This option demonstrates the use of tuples in Rust. It declares a variable `tup` and assigns it a tuple containing an integer, a float, and a string, then prints the value of `tup` to the console.
        4 => {
            let tup = (42, 3.14, "Hello");
            println!("tup = {:?}", tup);
        },

        // This option demonstrates the use of constants in Rust. It declares a constant `PI` and assigns it the value of 3.14159, then prints the value of `PI` to the console.
        5 => {
            const PI: f64 = 3.14159;
            println!("PI = {}", PI);
        },

        // This option demonstrates the concept of shadowing in Rust. It declares a variable `x`, assigns it the value of 5, then shadows it by declaring a new variable `x` with the value of 10, and prints the value of `x` to the console.
        6 => {
            let x = 5;
            let x = x + 5; // Shadowing the previous variable `x` with a new value
            println!("x = {}", x);
        },

        // This option demonstrates the concept of scope and lifetime in Rust. It declares a variable `x` in an outer scope, then declares a new variable `x` in an inner scope, and prints the value of `x` to the console.
        7 => {
            let x = 5; // Outer scope variable
            {
                let x = 10; // Inner scope variable shadows the outer variable
                println!("Inner scope x = {}", x);
            }
            println!("Outer scope x = {}", x);
        },

        // This is the default case that will be executed if the user's selected option does not match any of the previous cases. It prints an error message to the console indicating that the selected option is not valid.
        _ => println!("The option [{}] is not valid. Please select a valid option.", _opc),
    }
}