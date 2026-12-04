import type { Metadata } from 'next';
import './globals.css';

export const metadata: Metadata = {
  title: 'Aloud',
  description: 'Personal listening and DJ practice app',
};

export default function RootLayout({
  children,
}: Readonly<{ children: React.ReactNode }>) {
  return (
    <html lang="zh-CN" data-theme="ivory">
      <body>{children}</body>
    </html>
  );
}
