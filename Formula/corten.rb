class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.46/corten"
  version "0.0.46"
  sha256 "0588c1b56aa88d91c5cdcc6b0266e81e1a393d0ca08a0197b00ad8ec960f89cc"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.46"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "ba776fe7404dc3ae11d9a9899aeb512a6ce19a1e113fa644f2e0de35514087e4"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "3d1270c569a3d4cfbdf4e1d28c23dfd8635f2da5bad6ab10100c695e29971876"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
