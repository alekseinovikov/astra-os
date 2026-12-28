//! Passes the settings of ESP-IDF to the linker.
fn main() {
    embuild::espidf::sysenv::output();
}
