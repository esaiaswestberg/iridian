use iridian_core::{Frame, UniverseId};

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct OutputError(pub String);

impl From<std::io::Error> for OutputError {
    fn from(error: std::io::Error) -> Self {
        Self(error.to_string())
    }
}

/// Sends frames to one destination, such as an Art-Net node or a USB device.
///
/// All methods are called on the output's own thread, so a driver may block.
pub trait OutputDriver: Send {
    /// The universes this output carries, if the show uses them.
    fn universes(&self) -> &[UniverseId];

    /// Sends the universes that this output carries.
    fn send(&mut self, frame: &Frame) -> Result<(), OutputError>;

    /// Called after each frame, whether or not there was anything in it to send. A driver can use it for what else goes over
    /// the same connection, but must not take much longer than a frame.
    fn after_frame(&mut self) {}

    /// Called when sending stops, because the output was disabled or removed. A driver can use it
    /// to tell receivers that this is intentional.
    fn stop(&mut self) {}
}
