//! Behaviour of the Workload-family value objects.
//! See specs/concepts/provisioning.md ## Workload / ## ServiceSpec / ## BatchSpec /
//! ## ContainerSpec / ## Volume / ## VolumeSource / ## ContainerProbe.

use provisioning_model::workload::{
    Completion, DeclaredContainerSpec, EnvEntry, EnvValue, OnFailure, ResourceRequest,
    RestartPolicy, VolumeMount,
};
use provisioning_model::{
    BatchSpec, ContainerProbe, ContainerSpec, ImageRef, ServiceSpec, Volume, VolumeSource, Workload,
};

fn declared() -> DeclaredContainerSpec {
    DeclaredContainerSpec {
        image: ImageRef::from("debian:12-slim"),
        command: vec!["coder".to_string(), "--run".to_string()],
        env: vec![
            EnvEntry {
                key: "LANG".to_string(),
                value: EnvValue::Value("C.UTF-8".to_string()),
            },
            EnvEntry {
                key: "REDIS_URL".to_string(),
                value: EnvValue::From("state-redis-url".to_string()),
            },
        ],
        volume_mounts: vec![VolumeMount {
            volume: "workspace".to_string(),
            path: "/workspace".to_string(),
            readonly: false,
        }],
        ports: vec![3000],
        container_probes: vec![ContainerProbe::Http {
            path: "/mcp".to_string(),
            timeout_secs: 5,
            retries: 3,
        }],
        resources: Some(ResourceRequest {
            cpu_millis: Some(500),
            memory_mib: Some(1024),
        }),
    }
}

#[test]
fn container_spec_from_declared_exposes_substituted_data() {
    let c = ContainerSpec::from_declared(declared());
    assert_eq!(c.image().name(), "debian:12-slim");
    assert_eq!(c.command(), &["coder".to_string(), "--run".to_string()]);
    assert_eq!(c.env().len(), 2);
    assert_eq!(c.volume_mounts().len(), 1);
    assert_eq!(c.ports(), &[3000]);
    assert_eq!(c.container_probes().len(), 1);
    assert!(c.resources().is_some());
}

#[test]
fn container_spec_serialises_to_declared_wire_form() {
    let c = ContainerSpec::from_declared(declared());
    let json = serde_json::to_value(&c).expect("serialize");
    // The wire form IS the declared carrier — its fields appear at the top level.
    assert_eq!(json["image"], "debian:12-slim");
    assert_eq!(json["ports"][0], 3000);
    assert_eq!(json["container_probes"][0]["http"]["path"], "/mcp");
}

#[test]
fn container_spec_deserialises_through_the_sole_constructor() {
    // Round-trip: serialised declared form deserialises back to an equal value,
    // landing through from_declared (the only wire path in).
    let c = ContainerSpec::from_declared(declared());
    let json = serde_json::to_string(&c).expect("serialize");
    let back: ContainerSpec = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, c);
}

#[test]
fn container_spec_rejects_unknown_field() {
    // deny_unknown_fields on the declared carrier rejects a fabricated extra key.
    let json = r#"{"image":"debian:12-slim","not_a_field":true}"#;
    assert!(serde_json::from_str::<ContainerSpec>(json).is_err());
}

#[test]
fn container_spec_minimal_declares_only_image() {
    // Every field except image is #[serde(default)] — a minimal declared
    // container is just an image.
    let json = r#"{"image":"alpine:3.21"}"#;
    let c: ContainerSpec = serde_json::from_str(json).expect("deserialize minimal");
    assert_eq!(c.image().name(), "alpine:3.21");
    assert!(c.command().is_empty());
    assert!(c.resources().is_none());
}

fn service() -> ServiceSpec {
    ServiceSpec {
        name: "agentry-dev-redis".to_string(),
        container: ContainerSpec::from_declared(DeclaredContainerSpec {
            image: ImageRef::from("docker.io/library/redis:7-alpine"),
            ..declared_empty()
        }),
        volumes: vec![Volume {
            name: "aof".to_string(),
            source: VolumeSource::Persistent {
                id: "redis-state".to_string(),
            },
        }],
        restart: RestartPolicy::Always,
        replicas: 1,
    }
}

fn declared_empty() -> DeclaredContainerSpec {
    DeclaredContainerSpec {
        image: ImageRef::from("placeholder"),
        command: vec![],
        env: vec![],
        volume_mounts: vec![],
        ports: vec![],
        container_probes: vec![],
        resources: None,
    }
}

fn batch() -> BatchSpec {
    BatchSpec {
        name: "brief-abc123".to_string(),
        container: ContainerSpec::from_declared(declared()),
        sidecars: vec![],
        volumes: vec![Volume {
            name: "workspace".to_string(),
            source: VolumeSource::GitClone {
                target_repo: "yg/agentry".to_string(),
                sha: "deadbeef".to_string(),
                branch: "develop".to_string(),
            },
        }],
        completion: Completion::AllSucceed,
        on_failure: OnFailure::Retry { max: 2 },
    }
}

#[test]
fn workload_name_reads_through_either_arm() {
    assert_eq!(Workload::Service(service()).name(), "agentry-dev-redis");
    assert_eq!(Workload::Batch(batch()).name(), "brief-abc123");
}

#[test]
fn workload_is_externally_tagged() {
    let w = Workload::Service(service());
    let json = serde_json::to_value(&w).expect("serialize");
    // External tagging: a top-level `service` key carrying the arm's object.
    assert!(
        json.get("service").is_some(),
        "expected externally-tagged `service` key: {json}"
    );
    assert!(json.get("batch").is_none());
}

#[test]
fn workload_service_round_trips() {
    let w = Workload::Service(service());
    let json = serde_json::to_string(&w).expect("serialize");
    let back: Workload = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, w);
}

#[test]
fn workload_batch_round_trips() {
    let w = Workload::Batch(batch());
    let json = serde_json::to_string(&w).expect("serialize");
    let back: Workload = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, w);
}

#[test]
fn volume_source_variants_round_trip() {
    for src in [
        VolumeSource::GitClone {
            target_repo: "yg/agentry".to_string(),
            sha: "abc".to_string(),
            branch: "develop".to_string(),
        },
        VolumeSource::HostBind {
            host_path: "/var/lib/agentry".to_string(),
        },
        VolumeSource::Persistent {
            id: "redis-state".to_string(),
        },
        VolumeSource::Empty,
    ] {
        let json = serde_json::to_string(&src).expect("serialize");
        let back: VolumeSource = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, src);
    }
}

#[test]
fn container_probe_variants_round_trip() {
    for probe in [
        ContainerProbe::Tcp {
            timeout_secs: 2,
            retries: 5,
        },
        ContainerProbe::Http {
            path: "/mcp".to_string(),
            timeout_secs: 5,
            retries: 3,
        },
        ContainerProbe::Exec {
            timeout_secs: 1,
            retries: 1,
        },
    ] {
        let json = serde_json::to_string(&probe).expect("serialize");
        let back: ContainerProbe = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, probe);
    }
}

/// A ra-query-shaped sidecar: an image, its serve command, the `:ro` workspace mount, the
/// served port, and the `/mcp` readiness probe — the declared form of the container the
/// `const RA_QUERY_SIDECAR_*` values in `sidecar.rs` hardcode today.
fn ra_query_sidecar() -> DeclaredContainerSpec {
    DeclaredContainerSpec {
        image: ImageRef::from("docker.io/library/rust:1.96"),
        command: vec!["ra-query".to_string(), "mcp".to_string()],
        env: vec![],
        volume_mounts: vec![VolumeMount {
            volume: "workspace".to_string(),
            path: "/workspace".to_string(),
            readonly: true,
        }],
        ports: vec![9000],
        container_probes: vec![ContainerProbe::Http {
            path: "/mcp".to_string(),
            timeout_secs: 5,
            retries: 10,
        }],
        resources: None,
    }
}

#[test]
fn batch_carries_sidecars_round_trip() {
    let mut b = batch();
    b.sidecars = vec![ContainerSpec::from_declared(ra_query_sidecar())];

    let json = serde_json::to_string(&b).expect("serialize");
    let back: BatchSpec = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, b);

    // The co-scheduled sidecar survived the round-trip, distinct from the primary.
    assert_eq!(back.sidecars.len(), 1);
    assert_eq!(
        back.sidecars[0].image().name(),
        "docker.io/library/rust:1.96"
    );
    assert_eq!(back.sidecars[0].ports(), &[9000]);
    assert_eq!(back.container.image().name(), "debian:12-slim");
}

#[test]
fn batch_without_sidecars_defaults_empty() {
    // `#[serde(default)]`: a Batch manifest predating the field (no `sidecars` key)
    // deserialises to no sidecar.
    let mut v = serde_json::to_value(batch()).expect("serialize");
    v.as_object_mut()
        .expect("batch is a json object")
        .remove("sidecars");
    assert!(v.get("sidecars").is_none());
    let back: BatchSpec = serde_json::from_value(v).expect("deserialize");
    assert!(back.sidecars.is_empty());
}
