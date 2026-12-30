//! Clean-room RayNeo iO firmware skeleton.
//! Stock binaries are not linked; hardware and cloud boundaries are defined from observed behavior.
#![allow(dead_code)]

mod band;
mod cloud;
mod control;
mod display;
mod features;
mod hardware;
mod ota;
mod ring;
mod rnlink;
mod router;
mod sim;
mod speech;
mod tailscale;

use std::env;

// A placeholder. Set GLASSES_RELAY_URL to the address of your own relay.
const RELAY: &str = "https://relay.example.ts.net/glasses";

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() >= 2 && args[1] == "--control" {
        let result = (|| {
            let raw = args.get(2).ok_or_else(|| {
                control::ControlError::new(400, "A JSON control request is required.")
            })?;
            let request = serde_json::from_str(raw).map_err(|_| {
                control::ControlError::new(400, "The control request is not valid JSON.")
            })?;
            let state = env::var_os("GLASSES_CONTROL_STATE").ok_or_else(|| {
                control::ControlError::new(500, "GLASSES_CONTROL_STATE is not configured.")
            })?;
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|_| control::ControlError::new(500, "System time is before Unix epoch."))?
                .as_millis() as u64;
            control::execute(std::path::Path::new(&state), request, now)
        })();
        match result {
            Ok(value) => println!("{value}"),
            Err(error) => {
                println!(
                    "{}",
                    serde_json::json!({"error": error.message, "status": error.status})
                );
                std::process::exit(1);
            }
        }
        return;
    }
    if args.len() >= 3 && args[1] == "--ask" {
        let question = args[2..].join(" ");
        let relay = tailscale::Relay::new(env::var("GLASSES_RELAY_URL").unwrap_or_else(|_| RELAY.to_owned()));
        match relay.ask(&question) {
            Ok(answer) => println!("{answer}"),
            Err(error) => {
                eprintln!("relay error: {error}");
                std::process::exit(1);
            }
        }
        return;
    }

    if args.len() >= 2 && args[1] == "--simulate" {
        let result = sim::run_simulation();
        println!("Captions: {:?}", result.captions);
        println!("Translations: {:?}", result.translations);
        println!("Task summary: {}", result.task_summary);
        let rewind: Vec<String> = result
            .rewind
            .iter()
            .map(|entry| entry.text.clone())
            .collect();
        println!("Rewind (15 min): {rewind:?}");
        println!("Search 'milk': {:?}", result.search_matches);
        println!("Neural actions: {:?}", result.neural_actions);
        return;
    }

    println!("RayNeo clean-room firmware skeleton");
}
