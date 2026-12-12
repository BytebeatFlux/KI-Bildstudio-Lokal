# KI-Bildstudio Lokal

A native Windows desktop application for local AI image generation, reference discovery and local image-library search — built with **Rust and Slint**.

KI-Bildstudio Lokal brings model selection, hardware-aware catalog filtering, local generation, web reference search, a metadata-indexed local image archive and batch processing into one desktop workflow.

## Download & install

**[Download Windows installer (.exe)](https://github.com/BytebeatFlux/KI-Bildstudio-Lokal/releases/latest/download/KI-Bildstudio-Lokal-Setup-0.9.0-x64.exe)** · **[Download portable ZIP](https://github.com/BytebeatFlux/KI-Bildstudio-Lokal/releases/latest/download/KI-Bildstudio-Lokal-Portable-0.9.0-x64.zip)** · [SHA-256 checksums](https://github.com/BytebeatFlux/KI-Bildstudio-Lokal/releases/latest/download/SHA256SUMS.txt) · [All releases](https://github.com/BytebeatFlux/KI-Bildstudio-Lokal/releases)

The setup wizard installs the app, checks and installs/updates the Microsoft Visual C++ runtime, and includes the stable-diffusion.cpp **Vulkan and CPU** engines. Target PCs do not need Rust, Cargo, Python, Node.js or a browser-based UI. Setup requests administrator permission once to install the application and system runtime. The bundled engines are read-only beside the application under Program Files; optional engine updates (for example CUDA) are stored in the current user's LocalAppData.

**Only AI model weights remain separate:** depending on the model they can occupy several gigabytes and have different license terms. Select and download the model inside the app after setup. NVIDIA CUDA can optionally be installed later from the app; Vulkan and CPU engines are included. Vulkan requires a current GPU driver from the hardware vendor. Use the CPU engine on systems without a usable Vulkan driver.

## Screenshots

The three current PNG screenshots are already included in the repository. They show the main Studio workspace, the hardware-aware model catalog, and the batch-processing workflow.

<p align="center">
  <a href="docs/screenshots/SC1.png"><img src="docs/screenshots/SC1.png" alt="KI-Bildstudio Lokal – Studio workspace" width="32%" /></a>
  <a href="docs/screenshots/SC2.png"><img src="docs/screenshots/SC2.png" alt="KI-Bildstudio Lokal – hardware-aware model catalog" width="32%" /></a>
  <a href="docs/screenshots/SC3.png"><img src="docs/screenshots/SC3.png" alt="KI-Bildstudio Lokal – batch processing for up to 50 images" width="32%" /></a>
</p>

## Highlights

- Native Rust/Slint desktop UI; no embedded browser frontend or Python WebUI.
- Local image catalog with recursive folder scanning, SQLite metadata index and a separate perceptual dHash similarity search.
- Web reference discovery through Wikimedia Commons, Openverse and web search; optional Pexels/Brave API keys and custom URLs.
- Up to 20 reference-image results, thumbnail gallery, large preview and model-capability-aware reference import.
- Batch processing of up to 50 input images, with one shared prompt or a prompt per image, shared negative prompt, skip-existing option, progress and cancellation.
- Hardware-aware model catalog using detected system RAM and GPU vendor/backend recommendation.
- Shared model components can be reused through NTFS hard links when possible, reducing duplicate disk usage.
- JPG and SVG export; the SVG path uses `vtracer`.

## Resource-conscious local catalog

The local text/metadata index does not need an additional CLIP, OCR or image-captioning model. It stores paths, timestamps, file sizes, extracted text metadata, compact dHash values and small cached thumbnails rather than full-size image copies. Indexing decodes images with bounds and processes files one at a time.

This reduces the memory overhead of catalog management, but does **not** make large diffusion models memory-free. Actual image generation still depends on the selected model, quantization, output resolution, number of variants, backend, system RAM and GPU VRAM.

## Detailed settings

| Setting | Available choices |
|---|---|
| Output size / aspect | 1:1, 16:9, 9:16, 4:3, 3:4, 16:8, wide and quick-test presets |
| Variants | 1, 2 or 4 |
| Steps | 1–100 |
| CFG scale | 1.0–15.0 in 0.1 increments |
| Seed | `-1` for random or a fixed seed value |
| Quick profiles | Turbo (8), Medium (16), Detail (28), adjustable afterwards |
| Prompt controls | Main prompt, separate negative prompt, prompt tiles and style modifiers |
| Search | Source, image type, aspect ratio, 8/12/20 results and optional commercial/editable license filter |
| Compute backend | Automatic, Vulkan, NVIDIA CUDA 12 or CPU fallback |
| Folders | Separate model, output and local image-library locations |
| Model filters | Search, installed models, fast models and reference-capable models |

Additional settings include custom image-source URLs, optional Pexels and Brave API credentials, stored default search filters and the local catalog root. Settings are divided into Studio, model catalog, batch workspace and general settings rather than being crowded into one panel.

## Batch processing

Add up to 50 images through the file picker or drag and drop. Use one prompt for the whole batch or enable individual prompts. Configure model, output format, steps, CFG and maximum reference pixel size. Completed outputs can be skipped; progress is shown per file and the batch can be cancelled.

## Model catalog

The current catalog includes model variants from FLUX.2 Klein, FLUX.3 Image Klein, Z-Image, Qwen-Image 2.1, Qwen-Image-Edit-2511, ERNIE-Image, Ideogram 4.0, MiniMax-H3-Image and MOSS-Image. Model weights are downloaded on demand and are not bundled with the installer. Each model retains its own license and usage conditions.

## Where the project is different

The goal is not to claim that no other image application has batch processing, a model catalog, a gallery or reference images. Established projects already cover many of those features. AUTOMATIC1111 is known for extensive parameter controls, extensions and batch options; Stability Matrix focuses on managing multiple generation packages and shared model resources; InvokeAI offers a powerful canvas, workflow and gallery environment.

KI-Bildstudio Lokal follows a different, deliberately compact desktop workflow: choose a local model using hardware-aware catalog information, find reference material from web sources or a personal indexed archive, bring supported references into the prompt workflow, and run up to 50 input images through a serial local batch. The native Rust/Slint UI, metadata-first local search, separate dHash similarity matching, model-aware reference checks and shared-model hard-link strategy are integrated in one Windows application. That combination and its focus on a guided local workflow are the project's distinguishing choices—not a claim that every individual feature is unique.

## Build and test on Windows

Requirements: Windows 10/11 x64. End users only need the installer; it includes the Microsoft C++ runtime and CPU/Vulkan engines. Source/installer builds require Rust stable with the MSVC target, Visual C++ Build Tools and Inno Setup 6.

```powershell
cd\
Set-ExecutionPolicy -Scope Process Bypass -Force
Set-Location 'C:\KI\KI-Bildstudio-Lokal'
.\PRUEFE-VORAUSSETZUNGEN.ps1
.\PRUEFE-QUELLCODE.ps1
cargo run --locked
```

For a portable package, extract the ZIP and run `START-PORTABLE.cmd`; it checks the Microsoft runtime, requests elevation if installation is needed, and launches the app with its adjacent CPU/Vulkan engine folders. For an installer build, install Inno Setup 6 and run `Build-Release.cmd`. The script checks that `VERSION.txt` and `Cargo.toml` match, resolves `Cargo.lock` if needed, runs compiler checks and regression tests, builds the release executable, creates the Inno Setup installer and portable ZIP, then writes SHA-256 checksums to `dist\SHA256SUMS.txt`. The setup installer and portable ZIP bundle the app, Microsoft Visual C++ runtime and pinned stable-diffusion.cpp CPU/Vulkan engines. Model weights are not bundled because they are large and have individual license terms; download a selected model inside the app. CUDA is optional and can be installed from the app. The Microsoft package is verified by Authenticode during release build, and the engine archives are pinned and SHA-256 verified. The package is currently not configured with a paid code-signing certificate, so Windows SmartScreen may show a first-run warning. Verify downloads and SHA-256 checksums through the official repository and release.

## License

Application source code: Apache-2.0. Engine binaries, model weights, LoRAs and other third-party assets may have separate licenses and terms. See `LICENSE` and `NOTICE`.
