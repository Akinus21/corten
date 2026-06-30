class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.23/corten"
  version "0.0.23"
  sha256 "34f9552eb4ee17f18122481933bb1c901f9dc9d133c893e2940c7e8a7eaf6fee"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.23"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "d131b5f72d57921925012c54b0ad2258d84730dffdcc4463ad3fd3317eb02fa7"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "10a33f2ddc69719930c1d74e477ae3af7681d82826b9c4fb60dc4bf5e4b3cce6"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
