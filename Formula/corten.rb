class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.31/corten"
  version "0.0.31"
  sha256 "2e6cc12fc4ad7acc7317d2e73210807085cc3ca9e18faa3b16d5f6b2e4a64c85"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.31"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "e67d7ab2a9819e957cc527b8d9ef1625ca2a88605e5281aee628bd7c78d90876"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "594ea8dcc14d8a24963789c434f733a49375b3b76c530f333d616c32295128f1"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
