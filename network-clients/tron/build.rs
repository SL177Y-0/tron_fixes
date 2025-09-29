use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() -> Result<(), Box<dyn std::error::Error>> {
	// Clone the Google API proto files if they don't exist
	let googleapis_dir = PathBuf::from("googleapis");
	if !googleapis_dir.exists() {
		println!("cargo:info=Cloning Google API proto files...");
		// Clone only the necessary part of the googleapis repository
		Command::new("git")
			.args([
				"clone",
				"--depth=1",
				"https://github.com/googleapis/googleapis.git",
			])
			.status()?;
	}

	// Clone the TRON protocol repository if it doesn't exist
	let protocol_dir = PathBuf::from("protocol");
	if !protocol_dir.exists() {
		println!("cargo:info=Cloning TRON protocol repository...");
		Command::new("git")
			.args(["clone", "https://github.com/tronprotocol/protocol.git"])
			.status()?;
	}
	// Tell Cargo to rerun this script if any files in the protocol directory change
	println!("cargo:rerun-if-changed=protocol");
	println!("cargo:rerun-if-changed=googleapis");

	// Compile protos
	let proto_files = vec![
		"protocol/api/api.proto",
		"protocol/core/Tron.proto",
		"protocol/core/contract/smart_contract.proto",
	];

	let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());

	let configuration = tonic_build::configure()
		.build_server(false)
		.build_client(true)
		.out_dir(&out_dir)
		.compile_well_known_types(true)
		.extern_path(".google.protobuf", "::prost_types");

	// Include both protocol and googleapis directories
	configuration.compile_protos(&proto_files, &["protocol", "googleapis"])?;

	println!("cargo:info=Proto files compiled successfully!");

	Ok(())
}
