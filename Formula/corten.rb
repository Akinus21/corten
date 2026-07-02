class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.34/corten"
  version "0.0.34"
  sha256 "c6b20d42daf3d83567a66d5afbff4c5e5ca628b9711dc5fabaf89ba60a08a792"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.34"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "864889495ff57b1e11411dc2926ac1d6f645afba858049f40830632a79196f95"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "d14089470edd1e5b9215de4e1f252dcebdbe25214eecafe8e3dd98f5a2d725f5"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
