class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.21/corten"
  version "0.0.21"
  sha256 "6e4fad0a1df4ced37eb94a9aa37ee5be2ca44a26e4a2d3edd7d880ab3399bbdb"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.21"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "841f07926a4a072d9e3b48d13aeec820f67ba7a7e42cf1aa5d1801346877fc1e"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "f30a34ef939e460a8882c50818da432396135178f1ce04ab2ff0091411f485ec"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
