use serde::Serialize;
use sysinfo::System;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
#[derive(Serialize, Clone)]
pub struct HardwareInfo {
    pub gpu_name: String,
    pub vendor: String,
    pub recommended_backend: String,
    pub vram_mb: u64,
    pub ram_gb: f64,
    /// Wie viel RAM steht der iGPU/shared Grafik grob zur Verfügung (für AMD/Intel iGPU)
    pub usable_ram_for_gpu_gb: f64,
    /// Ob Vulkan als Backend nutzbar erscheint (AMD/Intel/iGPU)
    pub vulkan_available: bool,
    /// Ob CUDA als Backend nutzbar erscheint (NVIDIA dGPU)
    pub cuda_available: bool,
}
pub fn detect() -> HardwareInfo {
  let mut sys = System::new(); sys.refresh_memory();
  let ram_gb = ((sys.total_memory() as f64) / 1073741824.0 * 10.0).round() / 10.0;
  let mut gpu_name = "Keine dedizierte GPU (CPU)".to_string();
  let mut vendor = "CPU".to_string(); let mut vram_mb = 0u64; let mut best_score = 0u64;
  let mut vulkan_available = false;
  let mut cuda_available = false;
  unsafe { if let Ok(fac) = CreateDXGIFactory1::<IDXGIFactory1>() {
    let mut i = 0;
    while let Ok(ad) = fac.EnumAdapters1(i) { i += 1;
      if let Ok(desc) = ad.GetDesc1() {
        if (desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32)) != 0 { continue; }
        let len = desc.Description.iter().position(|&c| c == 0).unwrap_or(128);
        let name = String::from_utf16_lossy(&desc.Description[..len]).trim().to_string();
        let mb = (desc.DedicatedVideoMemory as u64) / 1048576;
        let vendor_id = desc.VendorId;
        let is_nvidia = vendor_id == 0x10DE;
        let is_amd = vendor_id == 0x1002;
        let is_intel = vendor_id == 0x8086;
        if is_nvidia { cuda_available = true; }
        if is_amd || is_intel { vulkan_available = true; }
        let v_bonus = if is_nvidia { 100000 } else if is_amd { 50000 } else { 10000 };
        let score = mb + v_bonus;
        if score > best_score { best_score = score; gpu_name = name; vram_mb = mb;
          vendor = match vendor_id { 0x10DE => "NVIDIA", 0x1002 => "AMD", 0x8086 => "Intel", _ => "GPU" }.to_string(); }
      }
    }
  }}
  let usable_ram_for_gpu_gb = if vram_mb == 0 {
    (ram_gb * 0.40).round() / 10.0 * 10.0
  } else {
    (ram_gb * 0.25).round() / 10.0 * 10.0
  };
  let recommended_backend = if cuda_available { "cuda12".to_string() } else if vulkan_available { "vulkan".to_string() } else { "cpu".to_string() };
  HardwareInfo { gpu_name, vendor, recommended_backend, vram_mb, ram_gb, usable_ram_for_gpu_gb, vulkan_available, cuda_available }
}
