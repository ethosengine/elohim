//! Elohim protocol handlers
//!
//! Implements the request-response codec for sync protocol messages.
//! Wire format: 4-byte big-endian length prefix + MessagePack payload.

// TODO(elohim-hub-boundaries-design, row steward/node/src/p2p/*): Direction "secondary swarm for
// cluster ops" (section "Two libp2p swarms": blade-to-blade within a household; pod consensus;
// failover). The cluster protocol has an id only: no behaviour in `ElohimBehaviour`, no handler.

use std::io;

use futures::prelude::*;
use libp2p::request_response;

use crate::sync::protocol::SyncMessage;

/// Protocol identifier for the node's doc-sync protocol.
///
/// Renamed from `/elohim/sync/1.0.0` to `/elohim/doc-sync/1.0.0` to avoid
/// collision with elohim-storage's `/elohim/storage-sync/1.0.0` in the
/// unified swarm. The shard protocol id belongs to elohim-storage's
/// `ShardProtocol`, which the swarm negotiates directly.
pub const DOC_SYNC_PROTOCOL: &str = "/elohim/doc-sync/1.0.0";

/// Protocol identifier for hub-internal cluster operations between blades.
#[expect(
    dead_code,
    reason = "planned, not started: 2026-05-02-elohim-hub-boundaries-design.md, table 'What is hub-shape today vs not', row steward/node/src/p2p/*"
)]
pub const CLUSTER_PROTOCOL: &str = "/elohim/cluster/1.0.0";

/// Maximum message size (10 MB)
const MAX_MESSAGE_SIZE: usize = 10 * 1024 * 1024;

/// Length prefix size (4 bytes big-endian)
const LENGTH_PREFIX_SIZE: usize = 4;

/// Protocol type for the doc-sync protocol (required by libp2p 0.54 Codec trait).
#[derive(Debug, Clone)]
pub struct DocSyncProtocol;

impl AsRef<str> for DocSyncProtocol {
    fn as_ref(&self) -> &str {
        DOC_SYNC_PROTOCOL
    }
}

/// Codec for the Elohim doc-sync protocol.
/// Uses MessagePack serialization with length-prefixed framing.
#[derive(Debug, Clone, Default)]
pub struct SyncCodec;

#[async_trait::async_trait]
impl request_response::Codec for SyncCodec {
    type Protocol = DocSyncProtocol;
    type Request = SyncMessage;
    type Response = SyncMessage;

    async fn read_request<T>(
        &mut self,
        _protocol: &Self::Protocol,
        io: &mut T,
    ) -> io::Result<Self::Request>
    where
        T: AsyncRead + Unpin + Send,
    {
        read_message(io).await
    }

    async fn read_response<T>(
        &mut self,
        _protocol: &Self::Protocol,
        io: &mut T,
    ) -> io::Result<Self::Response>
    where
        T: AsyncRead + Unpin + Send,
    {
        read_message(io).await
    }

    async fn write_request<T>(
        &mut self,
        _protocol: &Self::Protocol,
        io: &mut T,
        req: Self::Request,
    ) -> io::Result<()>
    where
        T: AsyncWrite + Unpin + Send,
    {
        write_message(io, &req).await
    }

    async fn write_response<T>(
        &mut self,
        _protocol: &Self::Protocol,
        io: &mut T,
        resp: Self::Response,
    ) -> io::Result<()>
    where
        T: AsyncWrite + Unpin + Send,
    {
        write_message(io, &resp).await
    }
}

/// Read a length-prefixed MessagePack message from the stream.
async fn read_message<T>(io: &mut T) -> io::Result<SyncMessage>
where
    T: AsyncRead + Unpin + Send,
{
    let mut len_buf = [0u8; LENGTH_PREFIX_SIZE];
    io.read_exact(&mut len_buf).await?;
    let len = u32::from_be_bytes(len_buf) as usize;

    if len > MAX_MESSAGE_SIZE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "message too large: {} bytes (max {})",
                len, MAX_MESSAGE_SIZE
            ),
        ));
    }

    let mut buf = vec![0u8; len];
    io.read_exact(&mut buf).await?;

    rmp_serde::from_slice(&buf)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("msgpack decode: {}", e)))
}

/// Write a length-prefixed MessagePack message to the stream.
async fn write_message<T>(io: &mut T, msg: &SyncMessage) -> io::Result<()>
where
    T: AsyncWrite + Unpin + Send,
{
    let payload = rmp_serde::to_vec(msg).map_err(|e| {
        io::Error::new(io::ErrorKind::InvalidData, format!("msgpack encode: {}", e))
    })?;

    if payload.len() > MAX_MESSAGE_SIZE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "message too large: {} bytes (max {})",
                payload.len(),
                MAX_MESSAGE_SIZE
            ),
        ));
    }

    let len = (payload.len() as u32).to_be_bytes();
    io.write_all(&len).await?;
    io.write_all(&payload).await?;
    io.flush().await?;

    Ok(())
}
