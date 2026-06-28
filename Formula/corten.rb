class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.10/corten"
  version "0.0.10"
  sha256 "a9c9c8ccca2decf8d2091264f80cf304ee304c914b1ab61496f28b73b7198780"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.10"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "2d851e38e4af9a326f4f5ae0c3cf5f28ed21efd85ee95b0d1e0242072266c325"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "1fb7425182ce95a98ad8277ec807541e7d1aff5e72c61ec2ffaa5828e514486c"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
