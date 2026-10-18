//! Embedded simulator helpers (feature `embedded-sim`).
#![cfg(feature = "embedded-sim")]

use std::net::SocketAddr;

use facial_v2_pc_lib::sim::{FaultsArg, loopback_target};

#[test]
fn unspecified_discovery_address_becomes_loopback() {
    // Property: the sim never targets 0.0.0.0, but keeps the port.
    let target = loopback_target("0.0.0.0:47530".parse().expect("addr"));
    assert_eq!(
        target,
        "127.0.0.1:47530".parse::<SocketAddr>().expect("addr")
    );

    let specific: SocketAddr = "192.0.2.7:47530".parse().expect("addr");
    assert_eq!(loopback_target(specific), specific);
}

#[test]
fn faults_default_missing_fields_to_zero() {
    // Property: the UI may send only the faults it cares about.
    let faults: FaultsArg =
        serde_json::from_str(r#"{"dropRate":0.1,"silent":true}"#).expect("parse");
    let config = sim::FaultConfig::from(faults);

    assert_eq!(config.drop_rate, 0.1);
    assert!(config.silent);
    assert_eq!(config.reorder_rate, 0.0);
}
