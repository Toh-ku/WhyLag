//! CLI entrypoint for `WhyLag` (recording, offline diagnosis, and regression verification).

#[cfg(windows)]
use whylag_collector_win as _;
use whylag_engine as _;
use whylag_render as _;
use whylag_schema as _;

fn main() {
    println!("whylag-cli workspace skeleton initialized.");
}
