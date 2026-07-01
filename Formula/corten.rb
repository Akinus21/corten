class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.30/corten"
  version "0.0.30"
  sha256 "9a58152e96736318b3b9e4f3b5bba1de1c0da38c8d835e47de2aecaa56156ee0"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.30"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "2c4f69bb3aebf83a377cca69f9886998a8a91a37774155900edc613cd14a8c35"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "1ad26341d00c66d0c79213308f946d6b2579177d491db002e87e9f452c64bc7f"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
