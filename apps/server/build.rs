fn main() {
    // sqlx::migrate!() embeds migrations/ but Cargo doesn't track it: rebuild when a file is added.
    println!("cargo:rerun-if-changed=migrations");
}
