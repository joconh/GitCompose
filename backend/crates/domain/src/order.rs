//! The order services are deployed in, and the commands of their hooks.

use std::collections::HashSet;

/// The names, each after the ones it asks to come after. Ties keep the order
/// given. A name that is not in the list forces nothing, and a cycle does not
/// loop: each service still appears once.
pub fn deploy_order<'a>(services: &'a [(&'a str, Vec<String>)]) -> Vec<&'a str> {
    fn visit<'a>(
        index: usize,
        services: &'a [(&'a str, Vec<String>)],
        started: &mut HashSet<usize>,
        order: &mut Vec<&'a str>,
    ) {
        if !started.insert(index) {
            return;
        }
        let (name, after) = &services[index];
        for dependency in after {
            if let Some(next) = services.iter().position(|(n, _)| n == dependency)
                && services[next].0 != *name
            {
                visit(next, services, started, order);
            }
        }
        order.push(name);
    }

    let mut order = Vec::new();
    let mut started = HashSet::new();
    for index in 0..services.len() {
        visit(index, services, &mut started, &mut order);
    }
    order
}

/// Splits a command into words, honouring quotes and backslashes the way a
/// shell does for plain words. Nothing is expanded and no shell runs: use
/// `sh -c '...'` when a pipe or a variable is needed.
pub fn split_command(command: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            '\'' => {
                started = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => word.push(c),
                        None => return Err("a quote is not closed".into()),
                    }
                }
            }
            '"' => {
                started = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some(c @ ('"' | '\\')) => word.push(c),
                            Some(c) => {
                                word.push('\\');
                                word.push(c);
                            }
                            None => return Err("a quote is not closed".into()),
                        },
                        Some(c) => word.push(c),
                        None => return Err("a quote is not closed".into()),
                    }
                }
            }
            '\\' => {
                started = true;
                match chars.next() {
                    Some(c) => word.push(c),
                    None => return Err("a backslash ends the command".into()),
                }
            }
            c => {
                started = true;
                word.push(c);
            }
        }
    }
    if started {
        words.push(word);
    }
    if words.is_empty() {
        return Err("the command is empty".into());
    }
    Ok(words)
}
