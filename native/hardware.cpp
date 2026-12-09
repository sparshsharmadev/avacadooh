#include <algorithm>
#include <cstdint>

#ifdef _WIN32
#define NOMINMAX
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <dxgi.h>
#elif defined(__linux__)
#include <filesystem>
#include <fstream>
#include <string>
#endif

struct HardwareInfo {
    std::uint64_t ram_total_bytes;
    std::uint64_t ram_available_bytes;
    std::uint64_t dedicated_vram_bytes;
    std::uint64_t graphics_adapters;
};

extern "C" void avacadooh_hardware(HardwareInfo *info) noexcept {
    *info = {};
#ifdef _WIN32
    MEMORYSTATUSEX memory{};
    memory.dwLength = sizeof(memory);
    if (GlobalMemoryStatusEx(&memory)) {
        info->ram_total_bytes = memory.ullTotalPhys;
        info->ram_available_bytes = memory.ullAvailPhys;
    }

    IDXGIFactory1 *factory = nullptr;
    if (FAILED(CreateDXGIFactory1(IID_PPV_ARGS(&factory)))) return;
    for (UINT index = 0; ; ++index) {
        IDXGIAdapter1 *adapter = nullptr;
        if (FAILED(factory->EnumAdapters1(index, &adapter))) break;
        DXGI_ADAPTER_DESC1 description{};
        if (SUCCEEDED(adapter->GetDesc1(&description)) && !(description.Flags & DXGI_ADAPTER_FLAG_SOFTWARE)) {
            ++info->graphics_adapters;
            info->dedicated_vram_bytes = std::max(
                info->dedicated_vram_bytes, static_cast<std::uint64_t>(description.DedicatedVideoMemory));
        }
        adapter->Release();
    }
    factory->Release();
#elif defined(__linux__)
    try {
        std::ifstream memory("/proc/meminfo");
        std::string key;
        while (memory >> key) {
            if (key == "MemTotal:" || key == "MemAvailable:") {
                std::uint64_t kib = 0;
                memory >> kib;
                if (key == "MemTotal:") info->ram_total_bytes = kib * 1024;
                else info->ram_available_bytes = kib * 1024;
            }
            memory.ignore(4096, '\n');
        }

        std::error_code error;
        std::filesystem::directory_iterator card("/sys/class/drm", error);
        const std::filesystem::directory_iterator end;
        for (; !error && card != end; card.increment(error)) {
            const auto name = card->path().filename().string();
            if (name.rfind("card", 0) != 0 || name.find_first_not_of("0123456789", 4) != std::string::npos)
                continue;

            const auto device = card->path() / "device";
            std::ifstream vendor(device / "vendor");
            std::string vendor_id;
            if (!(vendor >> vendor_id)) continue;
            ++info->graphics_adapters;
            std::ifstream vram(device / "mem_info_vram_total");
            std::uint64_t bytes = 0;
            if (vram >> bytes)
                info->dedicated_vram_bytes = std::max(info->dedicated_vram_bytes, bytes);
        }
    } catch (...) {
        // Report whichever values were already available.
    }
#endif
}
