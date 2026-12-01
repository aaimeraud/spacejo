import qrcode from "qrcode-generator";

/** Cases d'un code QR (`true` = case sombre), ligne par ligne, que components/QrCode.tsx dessine lui-même en SVG
 * (sans insérer de HTML produit par la bibliothèque). Taille choisie automatiquement (type 0) ;
 * correction d'erreurs « M » (15 % de la surface peut être abîmée), le niveau courant pour un lien. */
export function qrMatrix(text: string): boolean[][] {
  const qr = qrcode(0, "M");
  qr.addData(text);
  qr.make();
  const size = qr.getModuleCount();
  return Array.from({ length: size }, (_, row) => Array.from({ length: size }, (_, col) => qr.isDark(row, col)));
}
