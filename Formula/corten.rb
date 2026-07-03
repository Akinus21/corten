class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.47/corten"
  version "0.0.47"
  sha256 "0eb86faf5458308e9a0c7683636016c70f0f4a035ab364bd95cf5ed855704930"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.47"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "f79e37fb961105b57e543167e956fc423578e250933c2409b8ef18864ba9dfc5"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "d44d22e9a8d3463371241f88d38ee816d79a21641afc9308e066b3d06f8f821c"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
