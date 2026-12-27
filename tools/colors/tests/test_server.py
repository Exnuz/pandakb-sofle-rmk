# SPDX-License-Identifier: MIT
"""Exercise the user's local server command without a browser or HID access."""
from pathlib import Path
import re
import subprocess
import sys
import unittest
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parents[1]


class ServerEntryPoint(unittest.TestCase):
    def test_cli_serves_complete_module_graph_with_utf8_and_local_policy(self):
        process = subprocess.Popen([sys.executable, str(ROOT / 'serve.py'), '--port', '0'],
                                   stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                   text=True, encoding='utf-8')
        try:
            line = process.stdout.readline()
            match = re.search(r'http://127\.0\.0\.1:(\d+)', line)
            self.assertIsNotNone(match, line)
            base = f'http://127.0.0.1:{match[1]}'
            assets = ['index.html', 'app.mjs', 'protocol.mjs', 'drafts.mjs', 'legacy.mjs', 'style.css', 'board-map.json','offline.js','manifest.webmanifest','pwa.js','previews.mjs','i18n.mjs','extended.mjs','editor.mjs','oled.mjs']
            for name in assets:
                with self.subTest(asset=name), urlopen(base + '/' + name, timeout=5) as response:
                    data = response.read()
                    self.assertEqual(response.status, 200)
                    self.assertEqual(data, (ROOT / 'web' / name).read_bytes())
                    data.decode('utf-8')
                    self.assertEqual(response.headers['Cache-Control'], 'no-store')
                    self.assertEqual(response.headers['X-Content-Type-Options'], 'nosniff')
                    self.assertIn("connect-src 'self'", response.headers['Content-Security-Policy'])
                    if name.endswith('.mjs'):
                        self.assertEqual(response.headers.get_content_type(), 'text/javascript')
                        self.assertEqual(response.headers.get_content_charset(), 'utf-8')
                    elif name.endswith('.html'):
                        self.assertEqual(response.headers.get_content_type(), 'text/html')
                        self.assertEqual(response.headers.get_content_charset(), 'utf-8')
        finally:
            process.terminate()
            process.wait(timeout=10)
            process.stdout.close()

    def test_help_is_available_without_starting_hardware_or_server(self):
        result = subprocess.run([sys.executable, str(ROOT / 'serve.py'), '--help'],
                                capture_output=True, text=True, timeout=10)
        self.assertEqual(result.returncode, 0)
        self.assertIn('--port', result.stdout)


if __name__ == '__main__':
    unittest.main()
