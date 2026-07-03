class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.43/corten"
  version "0.0.43"
  sha256 "dd9a22c2b1599d54eea2c98a6d3285f06981b5ea64aa31364fd110074a111534"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.43"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "bcde4e2b7c4f7766bc4046da35eb49cd2ffcab9e1ed75d8ce4085c3a9a8dbc90"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "cb25a3d4e9ae43ad443d20778e7b76bb8fbd9a4615a00962bbe2c4bcf2e65d7a"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
