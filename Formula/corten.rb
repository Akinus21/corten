class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.41/corten"
  version "0.0.41"
  sha256 "0a822c32bd3620aa3fc5d2ca4c090e046a9af27ac9d0be6e82e4d24fcea2bfa6"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.41"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "6f5c6ef1fcece84f7e285b64ed11f6ea85aba7b5e98d0acba757b7c4050d4fbd"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "b3f512a3b219ffe24e8e0b5028fe9574560ccf436f0e36f68398a28426a28daa"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
