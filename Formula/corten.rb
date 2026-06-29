class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.14/corten"
  version "0.0.14"
  sha256 "da2ea15f8be3da40674c263da527822debe6b374774ab8df3b0e4d5f7c14f247"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.14"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "5ce3095b85e17693b58f737570e4d86c8901a95ff21b82dc6f25ae4f10d21671"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "e00e0be5b7e9dbd535ddb18c4fa4ee28cc77cfb33398626b8c8fb54caa1bac71"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
