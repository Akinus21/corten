class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.48/corten"
  version "0.0.48"
  sha256 "f3287cde050ab300330b66ea4e1d40338d98f3329ab64ead903c7dc9e3aa1b75"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.48"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "c16b401a11ade99d2dff7ee7e067279d0c778e26c172c710fdca4710bddd07c3"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "4bb0318ccef76d9e6c7cebccda5defcd13d1c9d4347755c781c6dac06c7f8240"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
