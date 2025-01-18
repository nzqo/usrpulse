import websocket
import typer
import json

app = typer.Typer()


def on_message(ws, message):
    try:
        # Try to parse the message as JSON
        data = json.loads(message)
        # Pretty-print the JSON data
        pretty_message = json.dumps(data, indent=4)
        print("Received JSON message:\n", pretty_message)
    except json.JSONDecodeError:
        # If it's not valid JSON, print the raw message
        print("Received non-JSON message:", message)


def on_error(ws, error):
    print("Error:", error)


def on_close(ws, close_status_code, close_msg):
    print("WebSocket closed:", close_status_code, close_msg)


def on_open(ws):
    print("WebSocket connection opened")


@app.command()
def run_websocket(
    address: str = typer.Option("localhost", help="Address of the WebSocket server"),
    port: int = typer.Option(8080, help="Port of the WebSocket server"),
):
    """Connect to exposed websocket for status updates."""
    url = f"ws://{address}:{port}/status"
    ws = websocket.WebSocketApp(
        url,
        on_open=on_open,
        on_message=on_message,
        on_error=on_error,
        on_close=on_close,
    )

    ws.run_forever()


if __name__ == "__main__":
    app()
