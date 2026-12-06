//! Sync state and connected apps tracking
//!
//! Tracks:
//! - Connected elohim-app instances
//! - Sync progress for each app
//! - Overall sync state
//! - Data flow direction

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Connected elohim-app instance
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectedApp {
    /// App instance ID
    pub app_id: String,

    /// Device type
    pub device_type: DeviceType,

    /// Device name (e.g., "John's iPhone")
    pub device_name: Option<String>,

    /// Owner's agent key (links to imagodei identity)
    pub owner_agent_key: String,

    /// Owner display name
    pub owner_name: Option<String>,

    /// Connection status
    pub connection_status: ConnectionStatus,

    /// Sync direction
    pub sync_direction: SyncDirection,

    /// Last sync timestamp
    pub last_sync: u64,

    /// Current sync position
    pub sync_position: u64,

    /// Whether actively syncing right now
    pub is_syncing: bool,

    /// Sync progress if currently syncing
    pub sync_progress: Option<SyncProgressInfo>,

    /// When this app first connected
    pub first_seen: u64,

    /// Platform info
    pub platform: Option<String>,

    /// App version
    pub app_version: Option<String>,
}

/// Type of device running elohim-app
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum DeviceType {
    /// Desktop (Windows, macOS, Linux)
    Desktop,
    /// Mobile phone (iOS, Android)
    Phone,
    /// Tablet (iPad, Android tablet)
    Tablet,
    /// Web browser
    Web,
    /// Unknown device type
    Unknown,
}

/// Connection status
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ConnectionStatus {
    /// Currently connected
    Connected,
    /// Recently disconnected (within last hour)
    RecentlyDisconnected,
    /// Offline for extended period
    Offline,
    /// Never connected (pending first sync)
    Pending,
}

/// Direction of sync
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum SyncDirection {
    /// App is receiving data from node (download)
    Download,
    /// App is sending data to node (upload)
    Upload,
    /// Bidirectional sync
    Bidirectional,
    /// No active sync
    Idle,
}

/// Progress info for active sync
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncProgressInfo {
    /// Percentage complete (0-100)
    pub percent: u8,
    /// Items synced so far
    pub items_synced: u64,
    /// Total items to sync
    pub items_total: u64,
    /// Bytes transferred
    pub bytes_transferred: u64,
    /// Estimated time remaining (seconds)
    pub eta_secs: Option<u32>,
    /// Current item being synced
    pub current_item: Option<String>,
}

/// Overall sync progress for the node
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncProgress {
    /// Overall sync state
    pub state: SyncState,

    /// Total documents synced
    pub documents_synced: u64,

    /// Total blobs synced
    pub blobs_synced: u64,

    /// Total bytes stored
    pub total_bytes: u64,

    /// Sync position (monotonic, comparable across peers)
    pub position: u64,

    /// Last sync timestamp
    pub last_sync: u64,

    /// Sync lag (seconds behind leader)
    pub lag_secs: u32,

    /// Per-collection sync status
    pub collections: HashMap<String, CollectionSync>,
}

/// Sync state for the node
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum SyncState {
    /// Initial sync in progress
    InitialSync { progress_percent: u8 },
    /// Fully synced and live
    Synced,
    /// Syncing new content
    Syncing { items_pending: u64 },
    /// Paused (user requested)
    Paused,
    /// Error during sync
    Error { message: String },
    /// Not connected to network
    Disconnected,
}

/// Sync status for a specific collection
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectionSync {
    /// Collection name (e.g., "lamad-content", "presence")
    pub name: String,
    /// Items in this collection
    pub item_count: u64,
    /// Sync position for this collection
    pub position: u64,
    /// Whether synced
    pub synced: bool,
}

impl Default for SyncProgress {
    fn default() -> Self {
        Self {
            state: SyncState::Disconnected,
            documents_synced: 0,
            blobs_synced: 0,
            total_bytes: 0,
            position: 0,
            last_sync: 0,
            lag_secs: 0,
            collections: HashMap::new(),
        }
    }
}

/// Summary of connected apps for dashboard
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectedAppsSummary {
    /// Total connected apps
    pub total: usize,
    /// Currently syncing
    pub syncing: usize,
    /// By device type
    pub by_device: HashMap<String, usize>,
    /// By owner
    pub by_owner: HashMap<String, usize>,
}

impl ConnectedAppsSummary {
    pub fn from_apps(apps: &[ConnectedApp]) -> Self {
        let mut by_device: HashMap<String, usize> = HashMap::new();
        let mut by_owner: HashMap<String, usize> = HashMap::new();

        for app in apps {
            if app.connection_status == ConnectionStatus::Connected {
                let device = format!("{:?}", app.device_type);
                *by_device.entry(device).or_insert(0) += 1;

                let owner = app
                    .owner_name
                    .clone()
                    .unwrap_or_else(|| app.owner_agent_key.clone());
                *by_owner.entry(owner).or_insert(0) += 1;
            }
        }

        Self {
            total: apps
                .iter()
                .filter(|a| a.connection_status == ConnectionStatus::Connected)
                .count(),
            syncing: apps.iter().filter(|a| a.is_syncing).count(),
            by_device,
            by_owner,
        }
    }
}
