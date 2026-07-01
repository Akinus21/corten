class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.26/corten"
  version "0.0.26"
  sha256 "7070cd4417bd429651966e78781ca348bac4f280afa745daf86931705b6907c2"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.26"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "c7dfeca5868efad229eafdb7eabf9d6d32af771f04f1bcb71801f9826bd3eb57"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "b49be1b465b4d44c5469e63be21b86990ee4fcff3051babb5c37a2d9accd297b"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
