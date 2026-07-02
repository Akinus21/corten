class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.35/corten"
  version "0.0.35"
  sha256 "5333339d5b832577bb298b34d524670bfe87b011cac8762df5b8f7fa2932b610"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.35"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "25ca6209bd17295e604aaa69c86911c4de3e8bf2dd47785a1754859cffc833f7"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "db275238a57038aab7c0f6b42c8b6329e122d10eb1c6b52ab70fdd39f4ff6de6"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
