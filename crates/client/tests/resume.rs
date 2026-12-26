//! Capture after the device lost its power: it goes on after a moment, and
//! stays stopped when the device was off for longer or nobody wants it.

mod common;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use client::{Client, ClientConfig, ClientError};
use common::*;
use sim::{FaultConfig, SimHandle};

const LIMIT: Duration = Duration::from_secs(8);
const RECONNECT_LIMIT: Duration = Duration::from_secs(12);

/// A device that can lose its power, and a client capturing from it.
struct Bench {
    dir: TempDir,
    port: u16,
    addr: SocketAddr,
    sim: SimHandle,
    client: Client,
    log: FrameLog,
}

impl Bench {
    /// Starts capture and waits for frames.
    async fn capturing(tag: &str, tweak: impl FnOnce(&mut ClientConfig)) -> Self {
        let dir = TempDir::new(tag);
        let port = reserve_port();
        let sim = start_sim(port, Some(store_of(&dir)), |_| {});
        let addr = sim.control_addr();

        let client = start_client(dir.path(), port, addr, tweak).await;
        wait_for(LIMIT, "the simulator to be listed", || sees_sim(&client)).await;
        client
            .pair(sim_id(), KEY.to_owned(), false)
            .await
            .expect("pair");

        let mut log = FrameLog::new(client.take_frame_receiver().expect("frame receiver"));
        client.start_capture().await.expect("start capture");
        log.until(LIMIT, "frames before the loss", |l| l.count(0) >= 3)
            .await;

        Self {
            dir,
            port,
            addr,
            sim,
            client,
            log,
        }
    }

    /// Takes the power away until the client noticed it.
    async fn power_off(&mut self) {
        let dark = start_sim(reserve_port(), None, |_| {});
        std::mem::replace(&mut self.sim, dark).shutdown();

        wait_for(LIMIT, "the Offline state", || is_offline(&self.client)).await;
    }

    /// Gives the power back: the same device, freshly started.
    fn power_on(&mut self) {
        let addr = self.addr;
        self.sim = start_sim(self.port, Some(store_of(&self.dir)), |c| {
            c.control_bind = addr;
        });
    }

    /// Waits until the client is connected again.
    async fn reconnected(&self) {
        wait_for(RECONNECT_LIMIT, "the automatic reconnection", || {
            is_connected(&self.client)
        })
        .await;
    }

    /// Asserts that nothing goes on and the device was not told to start.
    async fn assert_stays_stopped(&self) {
        assert_eq!(self.client.resume_capture().await, Ok(None));
        assert_eq!(epoch_of(&self.client), None);
        assert_eq!(self.sim.stats().epoch, 0, "no START was sent");
    }
}

/// The session store, which outlives the power like the flash does.
fn store_of(dir: &TempDir) -> PathBuf {
    dir.path().join("sim-sessions.json")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn capture_goes_on_after_a_short_loss_of_power() {
    // Property: a device back after a moment captures again, with frames of
    // the new epoch, and the loss is not used a second time.
    let mut bench = Bench::capturing("resume-short", |_| {}).await;

    bench.power_off().await;
    bench.power_on();
    bench.reconnected().await;

    let epoch = bench
        .client
        .resume_capture()
        .await
        .expect("resume")
        .expect("a new epoch");
    assert_eq!(epoch_of(&bench.client), Some(epoch));
    bench
        .log
        .until(LIMIT, "frames of the new run", |l| {
            (0..3).all(|s| l.count_in_epoch(s, epoch) >= 3)
        })
        .await;

    assert_eq!(bench.client.resume_capture().await, Ok(None));
    assert_eq!(epoch_of(&bench.client), Some(epoch));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_device_switched_off_stays_stopped() {
    // Property: a device that was off for longer than the limit was switched
    // off, so capture waits for the user.
    let mut bench = Bench::capturing("resume-long", |c| {
        c.timing.resume_max_off_ms = 1000;
    })
    .await;

    bench.power_off().await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    bench.power_on();
    bench.reconnected().await;

    bench.assert_stays_stopped().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stop_or_a_disconnect_while_offline_counts() {
    // Property: the user's stop is kept although the device cannot take it,
    // and leaving the device ends the wish to capture too.
    let mut bench = Bench::capturing("resume-stop", |_| {}).await;
    bench.power_off().await;
    assert_eq!(
        bench.client.stop_capture().await,
        Err(ClientError::NotConnected)
    );
    bench.power_on();
    bench.reconnected().await;
    bench.assert_stays_stopped().await;

    bench.client.start_capture().await.expect("start capture");
    bench.power_off().await;
    bench.client.disconnect().await.expect("disconnect");
    bench.power_on();
    bench
        .client
        .connect(sim_id(), false)
        .await
        .expect("connect again");
    bench.assert_stays_stopped().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_lost_connection_alone_does_not_resume() {
    // Property: a device that never restarted was not without power, whatever
    // ended the connection.
    let bench = Bench::capturing("resume-link", |_| {}).await;
    let epoch = bench.sim.stats().epoch;

    // The uptime comes in whole seconds, so the device needs one behind it.
    tokio::time::sleep(Duration::from_millis(1200)).await;

    bench.sim.set_faults(FaultConfig {
        silent: true,
        ..FaultConfig::default()
    });
    wait_for(LIMIT, "the Offline state", || is_offline(&bench.client)).await;
    bench.sim.set_faults(FaultConfig::default());
    bench.reconnected().await;

    assert_eq!(bench.client.resume_capture().await, Ok(None));
    assert_eq!(epoch_of(&bench.client), None);
    assert_eq!(bench.sim.stats().epoch, epoch, "no START was sent");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn another_pc_using_the_device_meanwhile_ends_the_wish() {
    // Property: once another PC held the device after the loss, capture does
    // not start by itself when it is free again.
    let mut bench = Bench::capturing("resume-other", |_| {}).await;
    bench.power_off().await;

    // Kept from connecting until the other PC has the device.
    bench
        .client
        .set_auto_connect(sim_id(), false)
        .await
        .expect("hold");
    bench.power_on();

    let dir_two = TempDir::new("resume-other-pc");
    let second = start_client(dir_two.path(), 0, bench.addr, |c| {
        c.discovery_bind = "127.0.0.1:0".parse().expect("address");
        c.pc_name = "second-pc".to_owned();
    })
    .await;
    second.probe().await.expect("probe");
    wait_for(LIMIT, "the device to be listed", || sees_sim(&second)).await;
    second
        .pair(sim_id(), KEY.to_owned(), false)
        .await
        .expect("pair");

    bench
        .client
        .set_auto_connect(sim_id(), true)
        .await
        .expect("release");
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(is_offline(&bench.client), "the device is in use");

    second.disconnect().await.expect("disconnect");
    bench.reconnected().await;
    bench.assert_stays_stopped().await;
}
