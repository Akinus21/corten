class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.4/corten"
  version "0.0.4"
  sha256 "a9c9c8ccca2decf8d2091264f80cf304ee304c914b1ab61496f28b73b7198780"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.4"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "ea7e28c6e612538c10dcd4f37240e54557f3780b42f9b4174c4cb66caed5319b"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "6f2586dab3f14f4e359a1a4747d3cf7f2db5d5bacc6425a2653accdce52f6c36"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
