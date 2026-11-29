//! Wrapper around the `OpenRGB` client to make it friendlier to use.

mod command;
mod controller;
mod group;
mod led;
mod mode;
mod plugin;
mod segment;
mod zone;

use std::{net::SocketAddr, time::Duration};

pub use {command::*, controller::*, group::*, led::*, mode::*, segment::*, zone::*};

use tokio::net::ToSocketAddrs;

use crate::{
    DEFAULT_PROTOCOL, OpenRgbError,
    client::plugin::OpenRgbPlugin,
    data::{ControllerDescriptor, DeviceType},
    error::OpenRgbResult,
    protocol::{DEFAULT_ADDR, OpenRgbProtocol},
};

/// Client for the `OpenRGB` SDK server that provides methods to interact with `OpenRGB`.
///
/// By default, a connection is opened to the `OpenRGB` server at `127.0.0.1:6742`, using protocol version 5.
/// At the time of writing, the latest release (0.9) supports version 4, while the (1.0rc) release supports version 5.0.
///
///
/// # Example
pub struct OpenRgbClient {
    proto: OpenRgbProtocol,
}

/// A controller from the SDK inventory response.
#[derive(Debug)]
pub enum ControllerInventoryEntry {
    /// The descriptor was decoded successfully.
    Ready(Controller),
    /// The server supplied a descriptor whose body could not be decoded.
    Unavailable {
        /// The SDK ID of the controller.
        id: usize,
        /// Name, vendor, serial and location, if the descriptor prefix was readable.
        identity: Option<[String; 4]>,
        /// The body decoding error.
        error: OpenRgbError,
    },
}

impl OpenRgbClient {
    /// Connect to default `OpenRGB` server.
    ///
    /// Use [`OpenRgbClient::connect_to`] to connect to a specific server.
    ///
    /// # Example
    ///
    /// ```no_run
    /// # use openrgb2::{OpenRgbClient, OpenRgbResult};
    /// #
    /// # #[tokio::main]
    /// # async fn main() -> OpenRgbResult<()> {
    /// let client = OpenRgbClient::connect().await?;
    /// #
    /// # Ok(())
    /// # }
    /// ```
    pub async fn connect() -> OpenRgbResult<Self> {
        Self::connect_to(DEFAULT_ADDR, DEFAULT_PROTOCOL).await
    }

    /// Connect to `OpenRGB` server at given coordinates.
    ///
    /// Use [`OpenRgbClient::connect`] to connect to default server.
    ///
    /// # Arguments
    /// * `addr` - A socket address (eg: a `(host, port)` tuple)
    ///
    /// # Example
    /// ```no_run
    /// # use openrgb2::{OpenRgbClient, OpenRgbResult};
    /// #
    /// # #[tokio::main]
    /// # async fn main() -> OpenRgbResult<()> {
    /// let client = OpenRgbClient::connect_to("127.0.0.1:6379", 5).await?;
    /// #
    /// # Ok(())
    /// # }
    /// ```
    pub async fn connect_to(
        addr: impl ToSocketAddrs + std::fmt::Debug + Copy,
        protocol_version: u32,
    ) -> OpenRgbResult<Self> {
        let client = OpenRgbProtocol::connect_to(addr, protocol_version).await?;
        Ok(Self { proto: client })
    }

    /// Connect and check the connected TCP endpoints before sending any SDK bytes.
    ///
    /// The check receives the actual local address first and the peer address
    /// second. It runs once on the socket that will perform the SDK handshake.
    ///
    /// # Errors
    ///
    /// Returns a connection error if dialing or reading endpoints fails. If the
    /// check returns an error, the socket is closed and that error is returned
    /// unchanged. An accepted socket proceeds with normal protocol negotiation.
    pub async fn connect_to_checked(
        addr: impl ToSocketAddrs + std::fmt::Debug + Copy,
        protocol_version: u32,
        check: impl FnOnce(SocketAddr, SocketAddr) -> OpenRgbResult<()>,
    ) -> OpenRgbResult<Self> {
        let proto = OpenRgbProtocol::connect_to_checked(addr, protocol_version, check).await?;
        Ok(Self { proto })
    }
}

impl OpenRgbClient {
    /// Returns all available `OpenRGB` controllers as a `ControllerGroup`.
    ///
    /// # Errors
    ///
    /// This function returns an error if communication with the `OpenRGB` SDK server fails.
    pub async fn get_all_controllers(&self) -> OpenRgbResult<ControllerGroup> {
        let ids = self.inventory_ids().await?;
        let mut controllers = Vec::with_capacity(ids.len());
        for id in ids {
            let c_data = self.proto.get_controller(id).await?;
            let controller = Controller::new(id as usize, self.proto.clone(), c_data);
            controllers.push(controller);
        }
        Ok(ControllerGroup::new(controllers))
    }

    /// Reads the controller inventory in server order, retaining descriptor body errors per ID.
    /// Communication and inventory enumeration errors abort the entire read.
    /// A subsequent mode change on this connection requires its observed inventory to remain current.
    pub async fn get_controller_inventory(&self) -> OpenRgbResult<Vec<ControllerInventoryEntry>> {
        let ids = self.inventory_ids().await?;
        let descriptors = self.proto.get_controller_descriptors(ids).await?;
        Ok(descriptors
            .into_iter()
            .map(|(id, ControllerDescriptor(descriptor))| match descriptor {
                Ok(data) => ControllerInventoryEntry::Ready(Controller::new(
                    id as usize,
                    self.proto.clone(),
                    data,
                )),
                Err(failure) => ControllerInventoryEntry::Unavailable {
                    id: id as usize,
                    identity: failure.identity,
                    error: failure.error,
                },
            })
            .collect())
    }

    async fn inventory_ids(&self) -> OpenRgbResult<Vec<u32>> {
        if self.proto.get_protocol_version() >= 6 {
            return Ok(self.proto.get_controller_ids().await?.ids);
        }
        let count = self.proto.get_controller_count().await?;
        if count > 128 {
            return Err(OpenRgbError::ProtocolError(
                "OpenRGB controller count exceeds 128".into(),
            ));
        }
        Ok((0..count).collect())
    }

    /// Returns all controllers of a specific type.
    ///
    /// Use `ControllerGrou::split_per_type` to get all controllers per type.
    ///
    /// # Errors
    ///
    /// This function returns an error if communication with the `OpenRGB` SDK server fails.
    pub async fn get_controllers_of_type(
        &self,
        device_type: DeviceType,
    ) -> OpenRgbResult<ControllerGroup> {
        let group = self.get_all_controllers().await?;
        group.split_per_type().remove(&device_type).ok_or_else(|| {
            OpenRgbError::CommandError(format!("No controllers of type {device_type:?} found"))
        })
    }

    /// Gets a controller by its index.
    ///
    /// # Errors
    ///
    /// This function returns an error if communication with the `OpenRGB` SDK server fails.
    #[deprecated = "With SDK v6, id's and controller indices are no longer the same. Use `get_all_controllers()` instead"]
    pub async fn get_controller(&self, i: usize) -> OpenRgbResult<Controller> {
        let c_data = self.proto.get_controller(i as u32).await?;
        Ok(Controller::new(i, self.proto.clone(), c_data))
    }
}

// delegation if it would exist
impl OpenRgbClient {
    /// Returns the protocol version for this client.
    pub fn get_protocol_version(&mut self) -> u32 {
        self.proto.get_protocol_version()
    }

    /// Sets the name for this client's connection.
    ///
    /// This is viewable in the `OpenRGB` SDK server tab
    pub async fn set_name(&mut self, name: impl Into<String>) -> OpenRgbResult<()> {
        self.proto.set_name(name).await
    }

    /// Returns the available profiles on `OpenRGB`
    pub async fn get_profiles(&self) -> OpenRgbResult<Vec<String>> {
        self.proto.get_profiles().await
    }

    /// Saves the current profile with the given name.
    pub async fn save_profile(&self, name: impl Into<String>) -> OpenRgbResult<()> {
        self.proto.save_profile(name).await
    }

    /// Load the profile with the given name.
    pub async fn load_profile(&self, name: impl Into<String>) -> OpenRgbResult<()> {
        self.proto.load_profile(name).await
    }

    /// Deletes the profile with the given name.
    pub async fn delete_profile(&self, name: impl Into<String>) -> OpenRgbResult<()> {
        self.proto.delete_profile(name).await
    }

    /// Returns the number of controllers connected to `OpenRGB`.
    pub async fn get_controller_count(&mut self) -> OpenRgbResult<u32> {
        self.proto.get_controller_count().await
    }

    /// Forces the `OpenRGB` instance to rescan for devices.
    pub async fn rescan_devices(&self) -> OpenRgbResult<()> {
        self.proto.rescan_devices(Duration::from_secs(1)).await
    }

    /// Returns a list of available plugins installed on `OpenRGB`.
    pub async fn get_plugins(&self) -> OpenRgbResult<Vec<OpenRgbPlugin>> {
        let plugins_raw = self.proto.get_plugins().await?;
        let plugins = plugins_raw.into_iter().map(OpenRgbPlugin::from).collect();
        Ok(plugins)
    }
}
