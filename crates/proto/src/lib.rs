/// Generated protobuf + gRPC types for the Kokoro platform.
pub mod kokoro {
    pub mod common {
        pub mod v1 {
            tonic::include_proto!("kokoro.common.v1");
        }
    }
    pub mod artifact {
        pub mod v1 {
            tonic::include_proto!("kokoro.artifact.v1");
        }
    }
    pub mod lab {
        pub mod v1 {
            tonic::include_proto!("kokoro.lab.v1");
        }
    }
    pub mod engine {
        pub mod v1 {
            tonic::include_proto!("kokoro.engine.v1");
        }
    }
    pub mod platform {
        pub mod v1 {
            tonic::include_proto!("kokoro.platform.v1");
        }
    }
    pub mod payment {
        pub mod v1 {
            tonic::include_proto!("kokoro.payment.v1");
        }
    }
}

// Convenience re-exports
pub use kokoro::artifact::v1 as artifact;
pub use kokoro::common::v1 as common;
pub use kokoro::engine::v1 as engine;
pub use kokoro::lab::v1 as lab;
pub use kokoro::payment::v1 as payment;
pub use kokoro::platform::v1 as platform;
