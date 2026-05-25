//! LessonsWriterClaude — LLM-driven sleeptime role that judges whether a
//! completed brief contains a generalizable lesson and, when it does, writes
//! that lesson to `.agentry/lessons.md` in the target repo (M3 #921).
//!
//! Slice A1: unit struct scaffold satisfying graph-specs concept-equivalence.
//! Slice B fills in the LLM invocation and lesson emit logic.
//!
//! See `specs/concepts/lessons.md ## LessonsWriterClaude`.

/// LLM-driven role (claude provider) that emits or skips a lesson per brief.
/// Unit struct in Slice A1; Slice B adds the LLM call field and run logic.
pub struct LessonsWriterClaude;
