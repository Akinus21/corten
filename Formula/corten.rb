class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.36/corten"
  version "0.0.36"
  sha256 "211bcd657253eedb86ecdda610476255515fc94df48da021452b445a9f35560d"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.36"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "5f25b8bb5b1d6e988617f4094ffcf7196c434d1d65f94bdecdf0291fd7007446"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "c5ba61f43b2a8477c630f0922b2b901b3ac3e050f243d861e72f1abf07f7e363"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
