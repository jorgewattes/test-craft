"""Dependency-free end-to-end test of the console executable over real stdio."""
import argparse
import json
import queue
import subprocess
import tempfile
import threading
from pathlib import Path


def check(exe, root, modern):
    process = subprocess.Popen([str(exe), '--demo', '--output-dir', str(root)],
                               stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                               stderr=subprocess.PIPE, text=True, encoding='utf-8')
    messages = queue.Queue()
    def read():
        for line in process.stdout:
            messages.put(line)
        messages.put(None)
    reader_thread = threading.Thread(target=read, daemon=True)
    reader_thread.start()
    sequence = 0
    def send(method, params=None, notification=False):
        nonlocal sequence
        sequence += 1
        params = {} if params is None else params
        if modern:
            params['_meta'] = {'io.modelcontextprotocol/protocolVersion': '2026-07-28',
                              'io.modelcontextprotocol/clientCapabilities': {}}
        request = {'jsonrpc': '2.0', 'method': method, 'params': params}
        if not notification:
            request['id'] = sequence
        process.stdin.write(json.dumps(request, ensure_ascii=False) + '\n')
        process.stdin.flush()
        if notification:
            return None
        line = messages.get(timeout=90)
        assert line is not None, 'Server exited before responding'
        response = json.loads(line)
        assert response['id'] == sequence, response
        assert 'error' not in response, response
        result = response['result']
        if modern:
            assert result['resultType'] == 'complete'
            assert result['_meta']['io.modelcontextprotocol/serverInfo']['name'] == 'test-craft'
        assert not result.get('isError', False), result
        return result
    def tool(name, arguments):
        result = send('tools/call', {'name': name, 'arguments': arguments})
        structured = result['structuredContent']
        assert json.loads(result['content'][0]['text']) == structured
        return structured
    try:
        if modern:
            assert '2026-07-28' in send('server/discover')['supportedVersions']
        else:
            result = send('initialize', {'protocolVersion': '2025-11-25', 'capabilities': {},
                                        'clientInfo': {'name': 'process-test', 'version': '1'}})
            assert result['protocolVersion'] == '2025-11-25'
            send('notifications/initialized', notification=True)
        tools = send('tools/list')['tools']
        assert len(tools) == 10
        for item in tools:
            assert item['inputSchema']['type'] == 'object'
        assert tool('bank_status', {})['demo']
        assert tool('category_list', {'limit': 1})['items']
        assert tool('question_search', {'status': 'ready', 'limit': 1})['items']
        question = {'title': 'Dobro de uma distância', 'category': 'Matemática',
                    'text': 'Qual é o dobro de {x} metros?',
                    'variables': [{'name': 'x', 'min': 1, 'max': 10, 'decimals': 0}],
                    'answers': [{'text': '{={x}*2} m', 'correct': True},
                                {'text': '{={x}*2+1} m', 'correct': False}]}
        assert tool('question_validate', question)['valid']
        args = {'title': 'Teste de integração MCP', 'students': ['Ana', 'Bruno'],
                'seed': 2026, 'same_questions': True, 'questions': [question]}
        draft = tool('exam_prepare', args)['draft_id']
        assert tool('exam_prepare', args)['draft_id'] == draft
        assert not root.exists(), 'Preparing a preview must not write files'
        preview = tool('exam_preview', {'draft_id': draft, 'include_key': True})
        other = tool('exam_preview', {'draft_id': draft, 'include_key': True, 'student_index': 1})
        assert preview['questions'][0]['answer_key'] == other['questions'][0]['answer_key']
        exported = tool('exam_export', {'draft_id': draft})
        assert tool('exam_export', {'draft_id': draft}) == exported
        for key in ('exam_pdf', 'answer_key_pdf'):
            assert Path(exported[key]).read_bytes().startswith(b'%PDF-')
        tool('exam_discard', {'draft_id': draft})
        process.stdin.close()
        assert process.wait(timeout=15) == 0
        assert not process.stderr.read().strip(), 'Unexpected server diagnostics'
    finally:
        if process.poll() is None:
            process.kill()
            process.wait(timeout=10)
        reader_thread.join(timeout=5)
        process.stdout.close()
        process.stderr.close()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--exe', type=Path, default=Path('target/debug/test-craft-mcp.exe'))
    exe = parser.parse_args().exe.resolve()
    assert exe.is_file(), exe
    app = Path(__file__).resolve().parents[1]
    checks = app / 'checks'
    checks.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='mcp-process-', dir=checks) as temporary:
        root = Path(temporary).resolve()
        assert root.is_relative_to(checks.resolve()), 'Test cleanup must remain in checks/'
        check(exe, root / 'legacy', False)
        check(exe, root / 'modern', True)
    config = json.loads(subprocess.run([str(exe), '--demo', '--print-config'],
                                      check=True, capture_output=True, text=True, encoding='utf-8').stdout)
    assert config['mcpServers']['test-craft']['command'] == str(exe)
    bad = subprocess.run([str(exe), '--unknown'], capture_output=True, text=True, encoding='utf-8')
    assert bad.returncode != 0 and not bad.stdout and bad.stderr
    print('MCP process checks passed: legacy/modern protocol, authoring, preview, answer keys, PDF export, idempotence and EOF.')


if __name__ == '__main__':
    main()
