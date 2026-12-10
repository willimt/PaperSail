using System;
using System.IO;
using System.Security.Cryptography;
using System.Text;

public static class UpdateFeedSigner
{
    private static readonly byte[] P256SpkiPrefix = new byte[]
    {
        0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2A, 0x86,
        0x48, 0xCE, 0x3D, 0x02, 0x01, 0x06, 0x08, 0x2A,
        0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07, 0x03,
        0x42, 0x00,
    };

    private static CngKey ImportPkcs8(byte[] pkcs8)
    {
        return CngKey.Import(pkcs8, CngKeyBlobFormat.Pkcs8PrivateBlob);
    }

    public static void VerifyPublicKeyMatches(string expectedPublicKeyBase64, string pkcs8KeyBase64)
    {
        if (string.IsNullOrWhiteSpace(expectedPublicKeyBase64))
        {
            throw new ArgumentException("Expected public key is required.", "expectedPublicKeyBase64");
        }
        if (string.IsNullOrWhiteSpace(pkcs8KeyBase64))
        {
            throw new ArgumentException("PKCS#8 private key is required.", "pkcs8KeyBase64");
        }

        byte[] expectedBytes = Convert.FromBase64String(expectedPublicKeyBase64.Trim());
        byte[] expectedPoint;
        if (expectedBytes.Length == 91)
        {
            for (int i = 0; i < P256SpkiPrefix.Length; i++)
            {
                if (expectedBytes[i] != P256SpkiPrefix[i])
                {
                    throw new InvalidOperationException("Expected public key does not use a valid P-256 SPKI header.");
                }
            }
            expectedPoint = new byte[65];
            Buffer.BlockCopy(expectedBytes, P256SpkiPrefix.Length, expectedPoint, 0, 65);
        }
        else if (expectedBytes.Length == 65)
        {
            expectedPoint = expectedBytes;
        }
        else
        {
            throw new InvalidOperationException(
                "Expected public key must be 91-byte SPKI or 65-byte SEC1 uncompressed P-256 key.");
        }

        if (expectedPoint[0] != 0x04)
        {
            throw new InvalidOperationException("Expected public key is not an uncompressed P-256 point.");
        }

        byte[] pkcs8 = Convert.FromBase64String(pkcs8KeyBase64.Trim());
        using (CngKey key = ImportPkcs8(pkcs8))
        using (ECDsaCng ecdsa = new ECDsaCng(key))
        {
            if (key.AlgorithmGroup != CngAlgorithmGroup.ECDsa || key.KeySize != 256)
            {
                throw new InvalidOperationException("Derived signing key is not ECDSA P-256.");
            }
            ECParameters parameters = ecdsa.ExportParameters(false);
            if (parameters.Q.X == null || parameters.Q.Y == null ||
                parameters.Q.X.Length != 32 || parameters.Q.Y.Length != 32)
            {
                throw new InvalidOperationException("Derived signing public key is not P-256.");
            }

            byte[] actualPoint = new byte[65];
            actualPoint[0] = 0x04;
            Buffer.BlockCopy(parameters.Q.X, 0, actualPoint, 1, 32);
            Buffer.BlockCopy(parameters.Q.Y, 0, actualPoint, 33, 32);

            int diff = 0;
            for (int i = 0; i < 65; i++)
            {
                diff |= expectedPoint[i] ^ actualPoint[i];
            }
            if (diff != 0)
            {
                throw new InvalidOperationException("Configured update public key does not match UPDATE_SIGNING_KEY.");
            }
        }
    }

    public static void SignManifestFile(string manifestPath, string signaturePath, string pkcs8KeyBase64)
    {
        byte[] payload = File.ReadAllBytes(manifestPath);
        byte[] keyBytes = Convert.FromBase64String(pkcs8KeyBase64.Trim());
        using (CngKey key = ImportPkcs8(keyBytes))
        using (ECDsaCng ecdsa = new ECDsaCng(key))
        {
            ecdsa.HashAlgorithm = CngAlgorithm.Sha256;
            byte[] sig = ecdsa.SignData(payload);
            if (sig.Length != 64)
            {
                throw new InvalidOperationException("Unexpected ECDSA P-256 signature length: " + sig.Length);
            }
            string tempPath = signaturePath + "." + Guid.NewGuid().ToString("N") + ".tmp";
            try
            {
                File.WriteAllText(tempPath, Convert.ToBase64String(sig), new UTF8Encoding(false));
                if (File.Exists(signaturePath))
                {
                    File.Replace(tempPath, signaturePath, null);
                }
                else
                {
                    File.Move(tempPath, signaturePath);
                }
            }
            finally
            {
                if (File.Exists(tempPath)) File.Delete(tempPath);
            }
        }
    }
}
