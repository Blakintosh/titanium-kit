//! The D3D11 device a host (or an offscreen caller) draws with.

use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use anyhow::{Context as _, Result, anyhow};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_UNKNOWN, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_DEBUG, D3D11_CREATE_DEVICE_FLAG,
    D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, DXGI_ERROR_DEVICE_HUNG,
    DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, DXGI_ERROR_DRIVER_INTERNAL_ERROR,
    IDXGIAdapter, IDXGIAdapter1, IDXGIDevice, IDXGIFactory2,
};
use windows::core::Interface;

/// How [`Gpu::create`] picks its device.
#[derive(Clone, Copy, Debug, Default)]
pub struct GpuOptions {
    /// Use WARP (the software rasterizer) whatever hardware there is.
    pub force_warp: bool,
    /// Fall back to WARP when no hardware adapter makes a feature level 11 device.
    pub allow_warp_fallback: bool,
    /// Ask for the debug layer (skipped silently when it isn't installed).
    pub debug: bool,
}

/// What DXGI says about the adapter a device is on: for an About box and a bug report.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdapterInfo {
    /// "NVIDIA GeForce RTX 4070".
    pub name: String,
    /// The PCI vendor id (0x10DE NVIDIA, 0x1002 AMD, 0x8086 Intel, 0x1414 Microsoft's WARP).
    pub vendor_id: u32,
    pub device_id: u32,
    /// Video memory on the card, in bytes (0 for an integrated adapter).
    pub dedicated_video_memory: u64,
    /// System memory set aside for the adapter, in bytes.
    pub dedicated_system_memory: u64,
    /// System memory the adapter shares with the CPU, in bytes.
    pub shared_system_memory: u64,
    /// The user-mode driver's version as Windows writes it ("32.0.15.6094"), when the driver says. For NVIDIA the
    /// release number is the last five digits: 32.0.15.6094 is 560.94.
    pub driver_version: Option<String>,
}

impl AdapterInfo {
    /// The driver version the way the vendor numbers its releases, when that is known: NVIDIA's "560.94" (the last
    /// five digits of the Windows version). Other vendors' numbers are the Windows version itself.
    pub fn driver_release(&self) -> Option<String> {
        let version = self.driver_version.as_deref()?;
        if self.vendor_id != 0x10DE {
            return Some(version.to_owned());
        }
        let parts: Vec<u32> = version.split('.').filter_map(|p| p.parse().ok()).collect();
        let [_, _, c, d] = parts[..] else { return Some(version.to_owned()) };
        let digits = (c % 10) * 10_000 + d;
        Some(format!("{}.{:02}", digits / 100, digits % 100))
    }
}

/// `CheckInterfaceSupport`'s version number (four 16-bit parts, high first) as "a.b.c.d".
pub(crate) fn driver_version_string(raw: i64) -> String {
    let raw = raw as u64;
    format!("{}.{}.{}.{}", (raw >> 48) & 0xFFFF, (raw >> 32) & 0xFFFF, (raw >> 16) & 0xFFFF, raw & 0xFFFF)
}

/// A D3D11 device and its immediate context, on the adapter GPUI uses (the first one that makes a feature level
/// 11.1 or 11.0 device), plus a cache of device-lifetime objects renderers share ([`Gpu::shared`]).
///
/// Not `Send`: it lives on the thread that made it (a host's render thread). The device is free-threaded, so
/// [`Gpu::device`] may be cloned to a worker to create objects there; the context must stay on this thread.
pub struct Gpu {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    factory: IDXGIFactory2,
    adapter: String,
    info: AdapterInfo,
    luid: [u8; 8],
    warp: bool,
    feature_level: D3D_FEATURE_LEVEL,
    shared: RefCell<HashMap<TypeId, Rc<dyn Any>>>,
    lost: RefCell<Option<String>>,
    generation: Cell<u64>,
}

impl Gpu {
    /// Creates a device: the first hardware adapter (DXGI order, as GPUI) that makes a feature level 11 device,
    /// else WARP when allowed.
    pub fn create(options: GpuOptions) -> Result<Gpu> {
        // SAFETY: plain factory creation.
        let factory: IDXGIFactory2 = unsafe { CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)) }
            .context("CreateDXGIFactory2")?;
        let mut last_error = None;
        if !options.force_warp {
            for index in 0.. {
                // SAFETY: enumerating adapters of a live factory; an error ends the list.
                let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
                    break;
                };
                match make_device(Some(&adapter), options.debug) {
                    Ok((device, context, level)) => {
                        return Gpu::wrap(device, context, factory, false, level);
                    }
                    Err(e) => last_error = Some(e),
                }
            }
            if !options.allow_warp_fallback {
                return Err(last_error.unwrap_or_else(|| anyhow!("no Direct3D 11 adapter")));
            }
        }
        let (device, context, level) = make_device(None, false).context("WARP device")?;
        Gpu::wrap(device, context, factory, true, level)
    }

    fn wrap(
        device: ID3D11Device,
        context: ID3D11DeviceContext,
        factory: IDXGIFactory2,
        warp: bool,
        level: D3D_FEATURE_LEVEL,
    ) -> Result<Gpu> {
        let dxgi: IDXGIDevice = device.cast()?;
        // SAFETY: COM queries on a live device.
        let dxgi_adapter = unsafe { dxgi.GetAdapter()? };
        // SAFETY: a plain query on a live adapter.
        let desc = unsafe { dxgi_adapter.GetDesc()? };
        // SAFETY: a plain query on a live adapter; the IID is the DXGI device interface's own.
        let driver = unsafe { dxgi_adapter.CheckInterfaceSupport(&IDXGIDevice::IID) }.ok().map(driver_version_string);
        let adapter = String::from_utf16_lossy(&desc.Description)
            .trim_matches(char::from(0))
            .to_string();
        let info = AdapterInfo {
            name: adapter.clone(),
            vendor_id: desc.VendorId,
            device_id: desc.DeviceId,
            dedicated_video_memory: desc.DedicatedVideoMemory as u64,
            dedicated_system_memory: desc.DedicatedSystemMemory as u64,
            shared_system_memory: desc.SharedSystemMemory as u64,
            driver_version: driver,
        };
        let mut luid = [0u8; 8];
        luid[..4].copy_from_slice(&desc.AdapterLuid.LowPart.to_le_bytes());
        luid[4..].copy_from_slice(&desc.AdapterLuid.HighPart.to_le_bytes());
        Ok(Gpu {
            device,
            context,
            factory,
            adapter,
            info,
            luid,
            warp,
            feature_level: level,
            shared: RefCell::new(HashMap::new()),
            lost: RefCell::new(None),
            generation: Cell::new(0),
        })
    }

    pub fn device(&self) -> &ID3D11Device {
        &self.device
    }

    /// The immediate context. Only on the thread that owns this `Gpu`.
    pub fn context(&self) -> &ID3D11DeviceContext {
        &self.context
    }

    pub(crate) fn factory(&self) -> &IDXGIFactory2 {
        &self.factory
    }

    /// The adapter's name ("NVIDIA GeForce RTX 4070").
    pub fn adapter_name(&self) -> &str {
        &self.adapter
    }

    /// The adapter's vendor, id, memory and driver version.
    pub fn adapter_info(&self) -> &AdapterInfo {
        &self.info
    }

    /// The adapter's LUID as 8 little-endian bytes.
    pub fn adapter_luid(&self) -> [u8; 8] {
        self.luid
    }

    pub fn is_warp(&self) -> bool {
        self.warp
    }

    /// 0xb100 (11.1) or 0xb000 (11.0).
    pub fn feature_level(&self) -> u32 {
        self.feature_level.0 as u32
    }

    /// Which device this is, counting from 1 within a host: it goes up each time the host recovers from a loss.
    pub fn generation(&self) -> u64 {
        self.generation.get()
    }

    pub(crate) fn set_generation(&self, g: u64) {
        self.generation.set(g);
    }

    /// A device-lifetime object of type `T` shared by every renderer on this device (state caches, shaders, lighting
    /// textures), made by `create` on first use. Dropped before the device itself.
    pub fn shared<T: 'static>(&self, create: impl FnOnce(&Gpu) -> T) -> Rc<T> {
        if let Some(existing) = self.shared_existing::<T>() {
            return existing;
        }
        // Not borrowed while `create` runs: it may ask for other shared objects.
        let made: Rc<T> = Rc::new(create(self));
        self.shared
            .borrow_mut()
            .entry(TypeId::of::<T>())
            .or_insert_with(|| made.clone() as Rc<dyn Any>);
        self.shared_existing::<T>().unwrap_or(made)
    }

    /// [`Gpu::shared`] with a fallible `create`; a failure caches nothing.
    pub fn try_shared<T: 'static, E>(
        &self,
        create: impl FnOnce(&Gpu) -> Result<T, E>,
    ) -> Result<Rc<T>, E> {
        if let Some(existing) = self.shared_existing::<T>() {
            return Ok(existing);
        }
        let made: Rc<T> = Rc::new(create(self)?);
        self.shared
            .borrow_mut()
            .entry(TypeId::of::<T>())
            .or_insert_with(|| made.clone() as Rc<dyn Any>);
        Ok(self.shared_existing::<T>().unwrap_or(made))
    }

    fn shared_existing<T: 'static>(&self) -> Option<Rc<T>> {
        let map = self.shared.borrow();
        map.get(&TypeId::of::<T>())
            .cloned()
            .and_then(|rc| rc.downcast::<T>().ok())
    }

    /// Why the device was removed, or `None` while it is healthy.
    pub fn removed_reason(&self) -> Option<String> {
        if let Some(reason) = self.lost.borrow().clone() {
            return Some(reason);
        }
        // SAFETY: a plain query on a live device.
        let hr = unsafe { self.device.GetDeviceRemovedReason() };
        match hr {
            Ok(()) => None,
            Err(e) => {
                let reason = e.message();
                *self.lost.borrow_mut() = Some(reason.clone());
                Some(reason)
            }
        }
    }

    /// True when `error` (from any D3D or DXGI call on this device) means the device is gone; it is then marked lost
    /// for good.
    pub fn is_loss(&self, error: &windows::core::Error) -> bool {
        let code = error.code();
        if code == DXGI_ERROR_DEVICE_REMOVED
            || code == DXGI_ERROR_DEVICE_RESET
            || code == DXGI_ERROR_DEVICE_HUNG
            || code == DXGI_ERROR_DRIVER_INTERNAL_ERROR
        {
            let mut lost = self.lost.borrow_mut();
            if lost.is_none() {
                *lost = Some(error.message());
            }
            return true;
        }
        self.removed_reason().is_some()
    }

    /// Marks the device lost (a test of the recovery path, or a loss found another way).
    pub fn mark_lost(&self, reason: &str) {
        let mut lost = self.lost.borrow_mut();
        if lost.is_none() {
            *lost = Some(reason.to_owned());
        }
    }

    /// True once the device was found removed.
    pub fn is_lost(&self) -> bool {
        self.lost.borrow().is_some()
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        // Everything made from the device goes first.
        self.shared.borrow_mut().clear();
        // SAFETY: the context is live; unbinding everything lets the objects above actually be released.
        unsafe {
            self.context.ClearState();
            self.context.Flush();
        }
    }
}

fn make_device(
    adapter: Option<&IDXGIAdapter1>,
    debug: bool,
) -> Result<(ID3D11Device, ID3D11DeviceContext, D3D_FEATURE_LEVEL)> {
    let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
    let adapter: Option<IDXGIAdapter> = adapter.map(|a| a.cast()).transpose()?;
    let attempt = |flags: D3D11_CREATE_DEVICE_FLAG| -> Result<(ID3D11Device, ID3D11DeviceContext, D3D_FEATURE_LEVEL)> {
        let mut device = None;
        let mut context = None;
        let mut level = D3D_FEATURE_LEVEL::default();
        let driver = if adapter.is_some() { D3D_DRIVER_TYPE_UNKNOWN } else { D3D_DRIVER_TYPE_WARP };
        // SAFETY: out-parameters are valid for the call; BGRA support is required for DirectComposition.
        unsafe {
            D3D11CreateDevice(
                adapter.as_ref(),
                driver,
                HMODULE::default(),
                flags,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                Some(&mut level),
                Some(&mut context),
            )
        }?;
        Ok((device.context("no device")?, context.context("no context")?, level))
    };
    let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
    if debug && let Ok(made) = attempt(flags | D3D11_CREATE_DEVICE_DEBUG) {
        return Ok(made);
    }
    attempt(flags)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_driver_version_reads_as_four_parts() {
        let raw = (32_i64 << 48) | (15_i64 << 16) | 6094;
        assert_eq!(driver_version_string(raw), "32.0.15.6094");
    }

    #[test]
    fn nvidia_release_numbers_are_the_last_five_digits() {
        let nvidia = AdapterInfo { vendor_id: 0x10DE, driver_version: Some("32.0.15.6094".into()), ..Default::default() };
        assert_eq!(nvidia.driver_release().as_deref(), Some("560.94"));
        let older = AdapterInfo { vendor_id: 0x10DE, driver_version: Some("26.21.14.4250".into()), ..Default::default() };
        assert_eq!(older.driver_release().as_deref(), Some("442.50"));
        let amd = AdapterInfo { vendor_id: 0x1002, driver_version: Some("31.0.21001.1".into()), ..Default::default() };
        assert_eq!(amd.driver_release().as_deref(), Some("31.0.21001.1"));
        assert_eq!(AdapterInfo::default().driver_release(), None);
    }
}
