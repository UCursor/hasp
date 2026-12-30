class Hasp < Formula
  desc "Fast, offline utility suite for designers and AI workflows"
  homepage "https://github.com/UCursor/hasp"
  version "0.7.1"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/UCursor/hasp/releases/download/v#{version}/hasp-macos-arm64.tar.gz"
      sha256 "7ecec8822ceed69b0682a1cd99dc8f0e4c2118871bc6f380638a9f03e35b3ac1"
    end
    on_intel do
      url "https://github.com/UCursor/hasp/releases/download/v#{version}/hasp-macos-x86_64.tar.gz"
      sha256 "cf2c3bdb267c4c3a368ff4b441f7adc57aa2fdda1d253eaa0044fec0d17a7024"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/UCursor/hasp/releases/download/v#{version}/hasp-linux-x86_64.tar.gz"
      sha256 "89c06958e75e5e9faaff46c3a39f34675b742145d205dbf0de40c70dcff10e94"
    end
    on_arm do
      url "https://github.com/UCursor/hasp/releases/download/v#{version}/hasp-linux-arm64.tar.gz"
      sha256 "d3d54b21f3595792fa3e1323b8ae7cdc6cca83697e3b9ff5174a0ce2ef29d465"
    end
  end

  def install
    bin.install "hasp"
    doc.install "LICENSE", "THIRD_PARTY_NOTICES.md"
  end

  test do
    assert_predicate bin/"hasp", :executable?
    system bin/"hasp", "--quit"
  end
end
