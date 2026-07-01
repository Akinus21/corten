class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.29/corten"
  version "0.0.29"
  sha256 "71924d3470a36f51805a47ef364a612a0e0b934c994b240bf513a3a7b859b7bc"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.29"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "84ab5e3dc04168a7860badfc02afab67a91e4f876fc358f4f9d543106ec6cae6"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "2afae8987b3d520b000105b132b0326b4a7603bc37932f8e83c767aacc7b4ecc"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
