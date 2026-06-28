class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.11/corten"
  version "0.0.11"
  sha256 "dc5c75c9332ee2f77490c03b8f4e3dbc29440a34ce8f5b0d520aaf3361742732"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.11"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "4e0cc77734770c560bb9dd1094192e471c09e0a1210bb4f6000f606d954a5f21"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "122a718b8c1442bd18938e3f1397e2f016f8855adac4bf9cc2e17d41e15a7229"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
