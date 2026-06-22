//! The `ImageBuilder` port: object-safe behind `&dyn`, and a consumer can read
//! both a pinned outcome and a smoke refusal.

use image::{ImageBuildError, ImageBuildOutcome, ImageBuilder};

struct PinnedBuilder;

impl ImageBuilder for PinnedBuilder {
    fn build(&self) -> Result<ImageBuildOutcome, ImageBuildError> {
        Ok(ImageBuildOutcome::Pinned {
            reference: "registry/app@sha256:abc".to_string(),
        })
    }
}

struct SmokeFailingBuilder;

impl ImageBuilder for SmokeFailingBuilder {
    fn build(&self) -> Result<ImageBuildOutcome, ImageBuildError> {
        Ok(ImageBuildOutcome::SmokeFailed {
            detail: "missing libc".to_string(),
        })
    }
}

#[test]
fn pinned_outcome_carries_the_reference() {
    let builder: &dyn ImageBuilder = &PinnedBuilder;
    match builder.build().expect("builds") {
        ImageBuildOutcome::Pinned { reference } => {
            assert_eq!(reference, "registry/app@sha256:abc");
        }
        other => panic!("expected Pinned, got {other:?}"),
    }
}

#[test]
fn smoke_failure_pins_nothing() {
    let builder: &dyn ImageBuilder = &SmokeFailingBuilder;
    assert!(matches!(
        builder.build().expect("builds"),
        ImageBuildOutcome::SmokeFailed { .. }
    ));
}
