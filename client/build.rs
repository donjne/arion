use ethers::contract::Abigen;

fn main() {
    Abigen::new("PrivateVault", "../PrivateVault.json")
        .unwrap()
        .generate()
        .unwrap()
        .write_to_file("src/contracts/private_vault.rs")
        .unwrap();
    
    println!("cargo:rerun-if-changed=../PrivateVault.json");
}