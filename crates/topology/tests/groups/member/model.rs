//! The `Member` model: a role kept at a headcount under a lifecycle, compared by
//! value.

use topology::{Member, MemberLifecycle};

#[test]
fn a_member_carries_role_lifecycle_and_headcount() {
    let member = Member {
        role: "coder".to_string(),
        lifecycle: MemberLifecycle::PerBrief,
        headcount: 1,
    };
    assert_eq!(member.role, "coder");
    assert_eq!(member.lifecycle, MemberLifecycle::PerBrief);
    assert_eq!(member.headcount, 1);
}

#[test]
fn members_are_equal_by_value() {
    let one = Member {
        role: "redis".to_string(),
        lifecycle: MemberLifecycle::Service,
        headcount: 1,
    };
    let two = Member {
        role: "redis".to_string(),
        lifecycle: MemberLifecycle::Service,
        headcount: 1,
    };
    assert_eq!(one, two);
}
