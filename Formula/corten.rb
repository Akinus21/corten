class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.33/corten"
  version "0.0.33"
  sha256 "634da246c44201a30a5fb2b2ace22cc23a05ffa417781a6a8c0d8c6b393ffeff"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.33"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "ca04952528da6323f84d6a2728f0e097e25470e44eaff2948185fd9d1711ec6b"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "7084352cd7c24b8337be25eb53a1634b788124d60bbf23d96aa3bee4b1af2a15"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
