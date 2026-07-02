class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.32/corten"
  version "0.0.32"
  sha256 "9478ef79fad0b9427cfafae6eca743f179b8ced49aea0a32e80c2335a07c5763"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.32"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "55f175d893dd10e541da7ea5db7aa5ce812186b344d520d0a3d82aee40991b91"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "0f4f4ea461f76b71790fed5d1fa84356dcd799ac69adc15d2e6cd5402668d997"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
