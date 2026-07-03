class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.49/corten"
  version "0.0.49"
  sha256 "e1f6194f1c1e240043b0f5acb335a1a41361f806a14362fb10b5b5d9ca5425e0"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.49"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "788b3eb5b98fde50432af1770c0b0112566ba05c13986462bc463161cc93cd20"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "7c66462a770faaa2df6773bb113674254cadc6b00565751902f311102cb7730e"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
