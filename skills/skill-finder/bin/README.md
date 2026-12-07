# Skill Finder executable

This directory contains the standalone Windows x64 executable. The Windows installer configures the skills library and places the package. The model files are too large for the repository. Extract the downloaded model package to `models/` beside the executable, or let the first `build` download it; `model.location` in `skill-finder.toml` selects another folder. On Linux and macOS, build and install the native executable. See the [installation guide](../../../INSTALL.md).

The Windows executable statically links the CPU build of Microsoft's ONNX Runtime 1.31.0. Its [license](onnxruntime-LICENSE.txt) and [third-party notices](onnxruntime-ThirdPartyNotices.txt) accompany the executable. Skill Finder uses the repository's [MIT License](../../../LICENSE).
