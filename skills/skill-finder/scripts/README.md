# Skill Finder executable

This directory contains the standalone Windows x64 executable. The Windows installer configures the skills library and places the package. Local model data lives in `models/` beside the selected index. On Linux and macOS, build and install the native executable. See the [installation guide](../../../INSTALL.md).

The Windows executable statically links the CPU build of Microsoft's ONNX Runtime 1.31.0. Its [license](onnxruntime-LICENSE.txt) and [third-party notices](onnxruntime-ThirdPartyNotices.txt) accompany the executable. Skill Finder uses the repository's [MIT License](../../../LICENSE).
