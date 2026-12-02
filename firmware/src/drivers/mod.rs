#[cfg(not(feature = "at1846s"))]
pub mod fd6818b;
/// 5RH "L" board (GM-5RH): AT1846S, compiled under the same module name.
#[cfg(feature = "at1846s")]
#[path = "at1846s.rs"]
pub mod fd6818b;
pub mod norflash;
pub mod rda5807;
pub mod st7735;
