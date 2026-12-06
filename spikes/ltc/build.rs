fn main() {
    let out = std::process::Command::new("brew")
        .args(["--prefix", "libltc"])
        .output()
        .unwrap();
    println!(
        "cargo:rustc-link-search={}/lib",
        String::from_utf8(out.stdout).unwrap().trim()
    );
    println!("cargo:rustc-link-lib=ltc");
}
