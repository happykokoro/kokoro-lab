use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let proto_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("proto");

    let proto_files = &[
        proto_root.join("kokoro/common/v1/types.proto"),
        proto_root.join("kokoro/common/v1/events.proto"),
        proto_root.join("kokoro/artifact/v1/artifact.proto"),
        proto_root.join("kokoro/lab/v1/lab_service.proto"),
        proto_root.join("kokoro/engine/v1/engine_service.proto"),
        proto_root.join("kokoro/platform/v1/auth.proto"),
        proto_root.join("kokoro/platform/v1/billing.proto"),
        proto_root.join("kokoro/platform/v1/bot_manager.proto"),
        proto_root.join("kokoro/payment/v1/payment_service.proto"),
    ];

    tonic_build::configure()
        .build_server(true)
        .build_client(true)
        .type_attribute(".", "#[derive(serde::Serialize, serde::Deserialize)]")
        .compile_protos(proto_files, &[&proto_root])?;

    // Re-run if any proto file changes
    for proto in proto_files {
        println!("cargo:rerun-if-changed={}", proto.display());
    }

    Ok(())
}
