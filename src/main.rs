#![forbid(unsafe_code)]
// SPDX-License-Identifier: GPL-3.0-or-later
//! sigmaos-appstream — query the installed application catalog.
//!
//! usage: sigmaos-appstream <command>
//!   search <query>            ranked search over name/id/keywords
//!   info <id>                 component details
//!   list [category]           list components (optionally by category)
//!   categories                list all categories in use
//!   stats                     catalog counts
//!
//! Scans /usr/share/{applications,metainfo,app-info},
//! /usr/local/share/*, and ~/.local/share/applications.

use std::process::ExitCode;

use sigmaos_appstream::Catalog;

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("sigmaos-appstream: {msg}");
    ExitCode::FAILURE
}

const USAGE: &str = "usage: sigmaos-appstream <command>\n\
         \n\
         commands:\n\
         \x20 search <query>\n\
         \x20 info <id>\n\
         \x20 list [category]\n\
         \x20 categories\n\
         \x20 stats";

fn usage() -> ! {
    eprintln!("{USAGE}");
    std::process::exit(2);
}

fn help() -> ! {
    println!("{USAGE}");
    std::process::exit(0);
}

fn load_catalog() -> Result<Catalog, ExitCode> {
    let mut cat = Catalog::new();
    match cat.scan_system() {
        Ok(_) => Ok(cat),
        Err(e) => Err(fail(format!("catalog scan failed: {e}"))),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        help();
    }
    let cat = match load_catalog() {
        Ok(c) => c,
        Err(code) => return code,
    };
    let Some(cmd) = args.first().map(String::as_str) else {
        usage()
    };
    let rest = &args[1..];

    match cmd {
        "stats" => {
            println!("components: {}", cat.len());
            let mut cats: Vec<String> = cat
                .iter()
                .flat_map(|c| c.categories.iter().cloned())
                .collect();
            cats.sort();
            cats.dedup();
            println!("categories: {}", cats.len());
            ExitCode::SUCCESS
        }
        "categories" => {
            let mut cats: Vec<String> = cat
                .iter()
                .flat_map(|c| c.categories.iter().cloned())
                .collect();
            cats.sort();
            cats.dedup();
            for c in cats {
                println!("{c}");
            }
            ExitCode::SUCCESS
        }
        "search" => {
            let Some(q) = rest.first() else { usage() };
            for c in cat.search(q).into_iter().take(50) {
                println!("{}\t{}\t{}", c.id, c.name, c.summary);
            }
            ExitCode::SUCCESS
        }
        "info" => {
            let Some(id) = rest.first() else { usage() };
            let id = id.strip_suffix(".desktop").unwrap_or(id);
            // Try exact id then desktop-id fallback.
            let c = cat.get(id).or_else(|| {
                cat.iter().find(|c| {
                    c.id == id
                        || c.id.ends_with(&format!(".{id}"))
                        || c.id.replace('.', "-").ends_with(id)
                })
            });
            match c {
                Some(c) => {
                    println!("Id: {}", c.id);
                    println!("Name: {}", c.name);
                    println!("Summary: {}", c.summary);
                    if !c.description.is_empty() {
                        println!("Description: {}", c.description);
                    }
                    if !c.categories.is_empty() {
                        println!("Categories: {}", c.categories.join(", "));
                    }
                    if !c.keywords.is_empty() {
                        println!("Keywords: {}", c.keywords.join(", "));
                    }
                    if !c.mime_types.is_empty() {
                        println!("MimeTypes: {}", c.mime_types.join(", "));
                    }
                    if !c.license.is_empty() {
                        println!("License: {}", c.license);
                    }
                    if !c.exec.is_empty() {
                        println!("Exec: {}", c.exec);
                    }
                    println!("Source: {}", c.source);
                    ExitCode::SUCCESS
                }
                None => fail(format!("component {id} not found")),
            }
        }
        "list" => {
            if let Some(cat_name) = rest.first() {
                for c in cat.by_category(cat_name).into_iter().take(200) {
                    println!("{}\t{}\t{}", c.id, c.name, c.summary);
                }
            } else {
                for c in cat.iter() {
                    println!("{}\t{}\t{}", c.id, c.name, c.summary);
                }
            }
            ExitCode::SUCCESS
        }
        _ => usage(),
    }
}
