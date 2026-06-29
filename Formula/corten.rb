class Corten < Formula
  desc "Rust-based file tagging system with FUSE virtual filesystem"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten.git"
  version "0.0.13"
  license "MIT"

  depends_on "rust" => :build
  depends_on "libfuse3" => :linux
  depends_on "macfuse" => :optional if OS.mac?

  def install
    # Build with fuse feature - FUSE libraries must be available
    system "cargo", "build", "--release", "--features", "fuse"
    bin.install "target/release/corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end