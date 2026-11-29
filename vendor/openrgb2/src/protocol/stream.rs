use std::{collections::HashMap, net::SocketAddr, pin::Pin, time::Duration};

use crate::{Acknowledge, OpenRgbError::ProtocolError, protocol::PacketId};
use crate::{DeserFromBuf, OpenRgbError, OpenRgbResult, ReceivedMessage, SerToBuf, WriteMessage};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpStream, ToSocketAddrs},
};

#[derive(Debug)]
pub(crate) struct RecvPacket {
    pub header: OpenRgbMessageHeader,
    data: Vec<u8>,
}

impl std::fmt::Display for RecvPacket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{:?} {:?} ({})",
            self.header.packet_id,
            self.data,
            String::from_utf8_lossy(&self.data)
        )
    }
}

impl RecvPacket {
    pub async fn read(stream: &mut TcpStream) -> OpenRgbResult<Self> {
        let header = OpenRgbMessageHeader::read(stream).await?;
        tracing::debug!("Read header {header:?}");
        Ok(Self {
            data: Self::read_data(stream, &header).await?,
            header,
        })
    }

    async fn read_data(
        stream: &mut TcpStream,
        header: &OpenRgbMessageHeader,
    ) -> OpenRgbResult<Vec<u8>> {
        // the header tells us exactly how long the packet is, so we might as well read it all at once
        if header.packet_size > 1024 * 1024 {
            return Err(ProtocolError("OpenRGB packet exceeds 1 MiB limit".into()));
        }
        let mut data = vec![0; header.packet_size as usize];
        stream.read_exact(&mut data).await?;
        Ok(data)
    }

    pub fn deser<T: DeserFromBuf>(self, protocol_version: u32) -> OpenRgbResult<T> {
        let mut recv = ReceivedMessage::new(&self.data, protocol_version);
        T::deserialize(&mut recv)
    }
}

/// Utility struct to write packets.
/// Some packets need to be prepended by their length.
/// This struct serializes the contents and prepends the length to the buffer.
#[derive(Debug)]
pub(crate) struct OpenRgbWritePacket<T: SerToBuf> {
    pub contents: T,
}

impl<T: SerToBuf> OpenRgbWritePacket<T> {
    pub fn new(contents: T) -> OpenRgbWritePacket<T> {
        Self { contents }
    }
}

impl<T: SerToBuf> SerToBuf for OpenRgbWritePacket<T> {
    fn serialize(&self, buf: &mut WriteMessage) -> OpenRgbResult<()> {
        let mut inner_buf = WriteMessage::new(buf.protocol_version());
        self.contents.serialize(&mut inner_buf)?;
        let len = inner_buf.len() + size_of::<u32>(); // + u32 to account for the length field itself
        buf.write_u32(len as u32);
        buf.write_slice(inner_buf.bytes());
        Ok(())
    }
}

#[derive(Debug)]
pub(crate) struct OpenRgbMessageHeader {
    pub packet_id: PacketId,
    pub device_id: u32,
    pub packet_size: u32,
}

impl DeserFromBuf for OpenRgbMessageHeader {
    fn deserialize(buf: &mut ReceivedMessage<'_>) -> OpenRgbResult<Self>
    where
        Self: Sized,
    {
        let magic = buf.read_value::<[u8; 4]>()?;
        if magic != Self::MAGIC {
            return Err(OpenRgbError::ProtocolError(format!(
                "expected OpenRGB magic value, got {magic:?}"
            )));
        }

        let device_id = buf.read_value::<u32>()?;
        let packet_id = buf.read_value::<PacketId>()?;
        let packet_size = buf.read_value::<u32>()?;
        Ok(Self {
            device_id,
            packet_id,
            packet_size,
        })
    }
}

impl OpenRgbMessageHeader {
    pub(crate) const MAGIC: [u8; 4] = *b"ORGB";

    async fn read(stream: &mut TcpStream) -> OpenRgbResult<Self> {
        // header is always 16 bytes long
        let mut buf = [0u8; 16];
        stream.read_exact(&mut buf).await?;
        let mut recv = ReceivedMessage::new(&buf, 0); // header is constant across protocol versions
        Self::deserialize(&mut recv)
    }

    async fn write(&self, stream: &mut TcpStream) -> OpenRgbResult<()> {
        let mut buf = WriteMessage::with_capacity(0, 16);
        buf.write_slice(&Self::MAGIC);
        buf.write_u32(self.device_id);
        buf.write_value(self.packet_id)?;
        buf.write_u32(self.packet_size);
        tracing::trace!("Writing header: {:?}", self);
        tracing::trace!("Writing header: {}", buf);
        stream.write_all(buf.bytes()).await?;
        Ok(())
    }
}

/// `tokio TcpStream` with an `OpenRGB` protocol version.
/// The version is tagged to all received and written packets, since packet format depends on protocol version.
pub(crate) struct ProtocolStream {
    stream: TcpStream,
    protocol_version: u32,
    // A snapshot may become stale while reading another controller's descriptor.
    // Track only IDs already described or addressed for output. A change
    // invalidates that ID until reconnect.
    controller_snapshots: HashMap<u32, Option<&'static str>>,
    check_inventory_before_mode: bool,
}

impl ProtocolStream {
    pub async fn connect<A: ToSocketAddrs>(
        addr: A,
        protocol_version: u32,
    ) -> std::io::Result<Self> {
        let stream = TcpStream::connect(addr).await?;
        Ok(Self {
            stream,
            protocol_version,
            controller_snapshots: HashMap::new(),
            check_inventory_before_mode: false,
        })
    }

    pub fn socket_addresses(&self) -> std::io::Result<(SocketAddr, SocketAddr)> {
        Ok((self.stream.local_addr()?, self.stream.peer_addr()?))
    }

    pub fn protocol_version(&self) -> u32 {
        self.protocol_version
    }

    pub fn set_protocol_version(&mut self, version: u32) {
        self.protocol_version = version;
    }

    /// Writes and receives a packet. Use this for packets that expect a response that is not an ACK.
    pub async fn request<I: SerToBuf, O: DeserFromBuf>(
        &mut self,
        device_id: u32,
        packet_id: PacketId,
        data: I,
    ) -> OpenRgbResult<O> {
        self.write_packet(device_id, packet_id, data).await?;
        let read = self.read_packet(device_id, packet_id).await?;
        self.recv_ack(device_id, packet_id).await?;
        Ok(read)
    }

    /// Writes and receives a packet. Use this for packets that don't expect a response (excluding ACK).
    pub async fn write<I: SerToBuf>(
        &mut self,
        device_id: u32,
        packet_id: PacketId,
        data: I,
    ) -> OpenRgbResult<()> {
        self.write_packet(device_id, packet_id, data).await?;
        self.recv_ack(device_id, packet_id).await?;
        Ok(())
    }

    pub async fn write_multiple<I: SerToBuf>(
        &mut self,
        packets: impl IntoIterator<Item = (u32, PacketId, I)>,
    ) -> OpenRgbResult<()> {
        let mut ids = Vec::new();
        for (device_id, packet_id, d) in packets {
            self.write_packet(device_id, packet_id, d).await?;
            ids.push((device_id, packet_id))
        }

        while !ids.is_empty() {
            let packet = self.recv_packet().await?;
            for &(device_id, request_id) in &ids {
                if let Some(device_id) = self.output_device(device_id, request_id) {
                    self.check_output_snapshot(device_id)?;
                }
            }

            if packet.header.packet_id.is_server_only() {
                continue;
            }

            if packet.header.packet_id != PacketId::Acknowledge {
                return Err(ProtocolError(format!(
                    "Expected acknowledge but received {}",
                    packet.header.packet_id
                )));
            }

            if !ids.iter().any(|(d_id, _)| *d_id == packet.header.device_id) {
                return Err(ProtocolError(format!(
                    "Received packet has invalid device id, received {} but expected one of {:?}",
                    packet.header.device_id, ids
                )));
            }

            ids.retain(|(d_id, _)| *d_id != packet.header.device_id);
            // todo: check ack status
        }
        Ok(())
    }

    #[allow(unused, reason = "might be used later")]
    async fn recv_ack(&mut self, device_id: u32, packet_id: PacketId) -> OpenRgbResult<()> {
        if self.protocol_version < 6 {
            return Ok(()); // only applies to protocol version 6 and up
        }

        // Drain this request's ACK even if a controller update invalidates it.
        // The next write to an unaffected controller must see a clean stream.
        let ack = self
            .read_packet::<Acknowledge>(device_id, PacketId::Acknowledge)
            .await?;
        if ack.packet_id != packet_id {
            return Err(OpenRgbError::ProtocolError(format!(
                "Received acknowledge contains unexpected packet id. Expected {}, got {}",
                packet_id, ack.packet_id
            )));
        }
        if let Some(device_id) = self.output_device(device_id, packet_id) {
            self.check_output_snapshot(device_id)?;
        }
        if !ack.status_code.is_ok() {
            return Err(OpenRgbError::ProtocolError(format!(
                "Acknowledge returned error: {:?}",
                ack
            )));
        }
        self.check_mode_inventory(packet_id)
    }

    /// Returns received packet without validating the device or packet id.
    pub async fn recv_packet(&mut self) -> OpenRgbResult<RecvPacket> {
        self.recv_packet_for_output(None).await
    }

    async fn recv_packet_for_output(
        &mut self,
        output_device: Option<u32>,
    ) -> OpenRgbResult<RecvPacket> {
        // This reads directly from the stream as opposed to other deserialisation
        let packet = RecvPacket::read(&mut self.stream).await?;
        if packet.header.packet_id == PacketId::DeviceListUpdated {
            return Err(ProtocolError(
                "OpenRGB inventory changed; discard session and rebind".into(),
            ));
        }
        if self.protocol_version < 6
            || packet.header.packet_id != PacketId::RGBControllerSignalUpdate
        {
            return Ok(packet);
        }
        if let Some(error) = Self::controller_update_error(&packet.data) {
            let device_id = packet.header.device_id;
            if let Some(status) = self.controller_snapshots.get_mut(&device_id) {
                status.get_or_insert(error);
            }
            if output_device == Some(device_id) {
                return Err(Self::output_invalidated(device_id, error));
            }
        }
        Ok(packet)
    }

    fn controller_update_error(data: &[u8]) -> Option<&'static str> {
        const UPDATE_LEDS: u32 = 0;
        const CONFIGURE_ZONE: u32 = 3;
        const SET_DEVICE_SPECIFIC_CONFIGURATION: u32 = 8;
        const SET_DEVICE_SPECIFIC_ZONE_CONFIGURATION: u32 = 9;
        const CONFIGURE_DEVICE: u32 = 10;
        const DEVICE_CHANGED: u32 = 11;
        const MALFORMED: &str = "malformed controller update";
        let Some((header, description)) = data.split_first_chunk::<8>() else {
            return Some(MALFORMED);
        };
        let (size, reason) = header.split_at(4);
        if u32::from_le_bytes(size.try_into().unwrap()) as usize != data.len() {
            return Some(MALFORMED);
        }
        let reason = u32::from_le_bytes(reason.try_into().unwrap());
        // SDK6 sends a color count for LED changes, and a device type for every
        // other reason. Neither description is needed to decide whether to rebind.
        if description.len() < if reason == UPDATE_LEDS { 2 } else { 4 } {
            return Some(MALFORMED);
        }
        match reason {
            CONFIGURE_ZONE
            | SET_DEVICE_SPECIFIC_CONFIGURATION
            | SET_DEVICE_SPECIFIC_ZONE_CONFIGURATION
            | CONFIGURE_DEVICE
            | DEVICE_CHANGED => Some("controller topology changed"),
            _ => None,
        }
    }

    fn output_device(&self, device_id: u32, request_id: PacketId) -> Option<u32> {
        (self.protocol_version >= 6
            && matches!(
                request_id,
                PacketId::RGBControllerUpdateLeds
                    | PacketId::RGBControllerUpdateZoneLeds
                    | PacketId::RGBControllerUpdateMode
            ))
        .then_some(device_id)
    }

    fn remember_controller(&mut self, device_id: u32) -> OpenRgbResult<()> {
        if self.controller_snapshots.len() >= 128
            && !self.controller_snapshots.contains_key(&device_id)
        {
            return Err(ProtocolError(
                "OpenRGB observed controller count exceeds 128".into(),
            ));
        }
        self.controller_snapshots.entry(device_id).or_insert(None);
        Ok(())
    }

    pub(crate) fn check_output_snapshot(&self, device_id: u32) -> OpenRgbResult<()> {
        if let Some(Some(error)) = self.controller_snapshots.get(&device_id) {
            return Err(Self::output_invalidated(device_id, error));
        }
        Ok(())
    }

    pub(crate) fn require_current_inventory_for_mode(&mut self) {
        self.check_inventory_before_mode = true;
    }

    // An inventory-based mode change relies on peer descriptions to establish
    // uniqueness. Check after draining pending notices and again after the ACK.
    fn check_mode_inventory(&self, packet_id: PacketId) -> OpenRgbResult<()> {
        if packet_id == PacketId::RGBControllerUpdateMode
            && self.check_inventory_before_mode
            && let Some((id, error)) = self
                .controller_snapshots
                .iter()
                .find_map(|(&id, &error)| error.map(|error| (id, error)))
        {
            return Err(Self::output_invalidated(id, error));
        }
        Ok(())
    }

    fn output_invalidated(device_id: u32, error: &str) -> OpenRgbError {
        ProtocolError(format!(
            "OpenRGB {error} for ID {device_id}; discard session and rebind"
        ))
    }

    async fn read_packet<T: DeserFromBuf>(
        &mut self,
        device_id: u32,
        packet_id: PacketId,
    ) -> OpenRgbResult<T> {
        loop {
            // Keep receiving packets until we get one that we don't ignore. This is likely the response we're looking for
            let packet = tokio::time::timeout(Duration::from_secs(1), self.recv_packet()).await??;

            if packet.header.packet_id.is_server_only()
                && packet.header.packet_id != packet_id.expected_response()
            {
                tracing::trace!(
                    "Received {} instead of expected {}, ignoring...",
                    packet.header.packet_id,
                    packet_id.expected_response()
                );
                continue;
            }

            let mut recv = ReceivedMessage::new(&packet.data, self.protocol_version());
            // tracing::debug!("Read packet data: {}", recv);
            match packet.header.packet_id {
                p if p != packet_id.expected_response() => {
                    return Err(OpenRgbError::ProtocolError(format!(
                        "Unexpected packet ID: expected {}, got {}",
                        packet_id.expected_response(),
                        packet.header.packet_id
                    )));
                }
                _ => {
                    if packet.header.device_id != device_id {
                        return Err(OpenRgbError::ProtocolError(format!(
                            "Unexpected device ID: expected {}, got {}",
                            device_id, packet.header.device_id
                        )));
                    }

                    let result = T::deserialize(&mut recv)?;
                    if self.protocol_version >= 6 && packet_id == PacketId::RequestControllerData {
                        self.remember_controller(device_id)?;
                    }
                    return Ok(result);
                }
            }
        }
    }

    pub(crate) async fn write_packet<T: SerToBuf>(
        &mut self,
        device_id: u32,
        packet_id: PacketId,
        data: T,
    ) -> OpenRgbResult<()> {
        let output_device = self.output_device(device_id, packet_id);
        if let Some(device_id) = output_device {
            self.remember_controller(device_id)?;
            self.check_output_snapshot(device_id)?;
        }
        if output_device.is_some()
            || matches!(
                packet_id,
                PacketId::RGBControllerUpdateLeds | PacketId::RGBControllerUpdateMode
            )
        {
            // Peek never consumes a partial packet. A pending notification must be
            // handled before an output write, using the existing bounded parser.
            loop {
                let mut byte = [0; 1];
                let mut buf = tokio::io::ReadBuf::new(&mut byte);
                let ready = std::future::poll_fn(|cx| {
                    use std::task::Poll;
                    match self.stream.poll_peek(cx, &mut buf) {
                        Poll::Pending => Poll::Ready(Ok(false)),
                        Poll::Ready(Ok(_)) => Poll::Ready(Ok(true)),
                        Poll::Ready(Err(e)) => Poll::Ready(Err(e)),
                    }
                })
                .await?;
                if !ready {
                    break;
                }
                let packet = self.recv_packet_for_output(output_device).await?;
                if !packet.header.packet_id.is_server_only() {
                    return Err(ProtocolError(
                        "Unexpected pending OpenRGB packet before output".into(),
                    ));
                }
            }
        }
        self.check_mode_inventory(packet_id)?;
        let mut buf = WriteMessage::new(self.protocol_version());
        data.serialize(&mut buf)?;
        let packet_size = buf.len() as u32;
        let header = OpenRgbMessageHeader {
            packet_id,
            device_id,
            packet_size,
        };
        header.write(&mut self.stream).await?;

        tracing::trace!("Writing packet: {}", buf);
        self.stream.write_all(buf.bytes()).await?;
        Ok(())
    }
}

impl AsyncRead for ProtocolStream {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        let pin = Pin::new(&mut self.stream);
        AsyncRead::poll_read(pin, cx, buf)
    }
}

impl AsyncWrite for ProtocolStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<Result<usize, std::io::Error>> {
        let pin = Pin::new(&mut self.get_mut().stream);
        AsyncWrite::poll_write(pin, cx, buf)
    }

    fn poll_flush(
        self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<(), std::io::Error>> {
        let pin = Pin::new(&mut self.get_mut().stream);
        AsyncWrite::poll_flush(pin, cx)
    }

    fn poll_shutdown(
        self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<(), std::io::Error>> {
        let pin = Pin::new(&mut self.get_mut().stream);
        AsyncWrite::poll_shutdown(pin, cx)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::OpenRgbClient;
    use tokio::{net::TcpListener, time::timeout};

    #[tokio::test]
    async fn rejected_tcp_check_closes_without_sending_sdk_bytes() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = listener.local_addr().unwrap();
        let checked = Cell::new(None);
        let connect = OpenRgbClient::connect_to_checked(endpoint, 6, |local, peer| {
            checked.set(Some((local, peer)));
            Err(ProtocolError("fixture refused the TCP peer".into()))
        });
        let server = async {
            let (mut stream, remote) = listener.accept().await.unwrap();
            let mut byte = [0];
            assert_eq!(stream.read(&mut byte).await.unwrap(), 0);
            (remote, stream.local_addr().unwrap())
        };
        let (result, addresses) = timeout(Duration::from_secs(3), async {
            tokio::join!(connect, server)
        })
        .await
        .unwrap();
        assert!(
            matches!(result, Err(ProtocolError(message)) if message == "fixture refused the TCP peer")
        );
        assert_eq!(checked.get(), Some(addresses));
    }

    async fn send_words(stream: &mut TcpStream, packet_id: PacketId, words: &[u32]) {
        OpenRgbMessageHeader {
            packet_id,
            device_id: 0,
            packet_size: size_of_val(words) as u32,
        }
        .write(stream)
        .await
        .unwrap();
        for &word in words {
            stream.write_u32_le(word).await.unwrap();
        }
    }

    #[tokio::test]
    async fn accepted_tcp_check_precedes_normal_sdk6_handshake() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = listener.local_addr().unwrap();
        let checked = Cell::new(None);
        let connect = OpenRgbClient::connect_to_checked(endpoint, 6, |local, peer| {
            checked.set(Some((local, peer)));
            Ok(())
        });
        let server = async {
            let (mut stream, remote) = listener.accept().await.unwrap();
            let version = RecvPacket::read(&mut stream).await.unwrap();
            assert_eq!(checked.get(), Some((remote, stream.local_addr().unwrap())));
            assert_eq!(version.header.packet_id, PacketId::RequestProtocolVersion);
            assert_eq!(version.data, 6u32.to_le_bytes());
            send_words(&mut stream, PacketId::RequestProtocolVersion, &[6]).await;
            send_words(
                &mut stream,
                PacketId::Acknowledge,
                &[PacketId::RequestProtocolVersion as u32, 0],
            )
            .await;

            let flags = RecvPacket::read(&mut stream).await.unwrap();
            assert_eq!(flags.header.packet_id, PacketId::SetClientFlags);
            send_words(&mut stream, PacketId::SetServerFlags, &[1]).await;
            send_words(
                &mut stream,
                PacketId::Acknowledge,
                &[PacketId::SetClientFlags as u32, 0],
            )
            .await;
        };
        let (client, ()) = timeout(Duration::from_secs(3), async {
            tokio::join!(connect, server)
        })
        .await
        .unwrap();
        assert_eq!(client.unwrap().get_protocol_version(), 6);
    }
}
