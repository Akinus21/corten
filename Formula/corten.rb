class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.12/corten"
  version "0.0.12"
  sha256 "04eb27c3ab1dad3536d57e5a6c149540013894c16a7b720382fc3545cce8f615"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.12"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "ac87004196435f01c77184a63cd2cb514c8828398db7d9b691a6dc5243a070e1"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "bd21ed25aca2dc6ab464c42c7ef406e93580742533d0cd3be3989a0ca042cc32"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
