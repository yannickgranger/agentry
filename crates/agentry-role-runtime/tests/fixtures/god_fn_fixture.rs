// DELIBERATELY BAD FIXTURE — used by tests/god_fn_rule_test.rs to verify the god_fn detector fires. DO NOT REFACTOR.
// A textbook god fn: >100 LOC body, >15 cyclomatic branches via nested match, 7 primitive params.

pub fn bad_god_fn(a: u32, b: u32, c: u32, d: u32, e: u32, f: u32, g: u32) -> u32 {
    let mut result: u32 = 0;

    match a {
        0 => {
            result += 1;
        }
        1 => {
            result += 2;
        }
        2 => {
            result += 3;
        }
        _ => {
            result += 4;
        }
    }

    match b {
        0 => {
            result += 10;
        }
        1 => {
            result += 20;
        }
        2 => {
            result += 30;
        }
        _ => {
            result += 40;
        }
    }

    match c {
        0 => {
            result += 100;
        }
        1 => {
            result += 200;
        }
        2 => {
            result += 300;
        }
        _ => {
            result += 400;
        }
    }

    if d == 0 {
        result += 1000;
    } else if d == 1 {
        result += 2000;
    } else if d == 2 {
        result += 3000;
    } else {
        result += 4000;
    }

    if e == 0 {
        result += 10000;
    } else if e == 1 {
        result += 20000;
    } else if e == 2 {
        result += 30000;
    } else {
        result += 40000;
    }

    match f {
        0 => {
            result += 100000;
        }
        1 => {
            result += 200000;
        }
        2 => {
            result += 300000;
        }
        _ => {
            result += 400000;
        }
    }

    match g {
        0 => {
            result += 1000000;
        }
        1 => {
            result += 2000000;
        }
        2 => {
            result += 3000000;
        }
        _ => {
            result += 4000000;
        }
    }

    if result > 5000000 {
        result -= 1;
    } else if result > 4000000 {
        result -= 2;
    } else if result > 3000000 {
        result -= 3;
    } else if result > 2000000 {
        result -= 4;
    } else {
        result -= 0;
    }

    result
}
