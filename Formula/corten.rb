class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.22/corten"
  version "0.0.22"
  sha256 "fcf2667bbbde1d8fac637533bed3bf231c78c4f34525252b1c445bbbc7282a32"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.22"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "6bb4490809815195770cde93ce5d86f7e75989807c77f57ac0c70c30e62dffec"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "f368300ecbe448d86557ab4f89dd1f5d2c91fb066500f78c095ef46c0754a1c4"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
