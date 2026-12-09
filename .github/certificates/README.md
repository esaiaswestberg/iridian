# Certificates

`DeveloperIDG2CA.cer` is Apple's intermediate certificate for Developer ID certificates (Developer ID Certification Authority, G2), issued by Apple Root CA, valid until 17 September 2031. Its SHA-256 fingerprint is `f16cd3c54c7f83cea4bf1a3e6a0819c8aaa8e4a1528fd144715f350643d2df3a`, which the release workflow checks before importing it. It is public, also at [apple.com/certificateauthority](https://www.apple.com/certificateauthority/).

GitHub's runners have it already. On a Mac of our own (see [docs/runners.md](../../docs/runners.md)), only the user who made the signing certificate has it, so without it the signing identity is not valid in the release job.
